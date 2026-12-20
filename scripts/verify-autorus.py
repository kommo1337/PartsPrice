from pathlib import Path
import argparse
import ctypes
from ctypes import wintypes
import datetime
import decimal
import hashlib
import http.client
import json
import os
import re
import shutil
import sqlite3
import ssl
import subprocess
import time

HOST = "public.api.autorus.ru"
PROFILE_PATH = "/papi/v1/profile/me"
OFFERS_PATH = "/papi/v1/product/offers"
BRANDS_PATH = "/papi/v1/product/brands"
MAX_RESPONSE = 16 * 1024 * 1024
MAX_TEXT = 16 * 1024
MAX_DEPTH = 64
MAX_ARRAY = 10_000
MAX_FIELDS = 128
MAX_PRODUCTS = 100
MAX_OFFERS = 5_000
MAX_KOP = 99_999_999_999
DEADLINE_SECONDS = 15
PROFILE_FIELDS = {"phone", "email", "name", "secondName", "birthday"}
PRODUCT_FIELDS = {"brand", "partNumber", "title", "tax", "offers"}
OFFER_FIELDS = {"price", "quantity", "availableInHours", "multiplicity", "returnable", "unit", "priceListUuid", "warehouse"}
OFFER_CORE_FIELDS = {"price", "quantity", "availableInHours", "multiplicity", "unit", "priceListUuid", "warehouse"}


class DataBlob(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("data", ctypes.POINTER(ctypes.c_byte))]


class JsonNumber(str):
    pass


def dpapi_unprotect(ciphertext):
    crypt32 = ctypes.WinDLL("crypt32", use_last_error=True)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    crypt32.CryptUnprotectData.argtypes = [ctypes.POINTER(DataBlob), wintypes.LPCWSTR, ctypes.POINTER(DataBlob), ctypes.c_void_p, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(DataBlob)]
    crypt32.CryptUnprotectData.restype = wintypes.BOOL
    kernel32.LocalFree.argtypes = [ctypes.c_void_p]
    kernel32.LocalFree.restype = ctypes.c_void_p
    native = ctypes.create_string_buffer(ciphertext, len(ciphertext))
    source = DataBlob(len(ciphertext), ctypes.cast(native, ctypes.POINTER(ctypes.c_byte)))
    output = DataBlob()
    if not crypt32.CryptUnprotectData(ctypes.byref(source), None, None, None, None, 1, ctypes.byref(output)):
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if not output.data or not output.size or output.size > 64 * 1024:
            raise ValueError("DPAPI returned an invalid secret")
        return bytearray(ctypes.string_at(output.data, output.size))
    finally:
        if output.data:
            ctypes.memset(output.data, 0, output.size)
            kernel32.LocalFree(output.data)


def load_token(database):
    connection = sqlite3.connect(f"file:{database.resolve().as_posix()}?mode=ro", uri=True)
    try:
        connection.execute("PRAGMA query_only=ON")
        row = connection.execute("SELECT p.ciphertext FROM sources s JOIN protected_secrets p ON p.profile_id=s.credentials_profile WHERE s.supplier=? AND s.source_type='ONLINE_API' AND p.secret_type='API_KEY'", ("АвтоРусь",)).fetchone()
        if row is None:
            raise ValueError("The linked AUTORUS API_KEY profile is missing")
        return dpapi_unprotect(row[0])
    finally:
        connection.close()


def unique_object(pairs):
    if len(pairs) > MAX_FIELDS:
        raise ValueError("JSON object field limit")
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate JSON object key")
        result[key] = value
    return result


def reject_constant(_):
    raise ValueError("Non-finite JSON number")


def checked_json(payload):
    if len(payload) > MAX_RESPONSE:
        raise ValueError("Response exceeds 16 MiB")
    text = bytes(payload).decode("utf-8")
    value = json.loads(text, parse_float=JsonNumber, parse_int=JsonNumber, parse_constant=reject_constant, object_pairs_hook=unique_object)
    stack = [(value, 1)]
    while stack:
        node, depth = stack.pop()
        if depth > MAX_DEPTH:
            raise ValueError("JSON depth limit")
        if isinstance(node, str) and len(node.encode("utf-8")) > MAX_TEXT:
            raise ValueError("JSON text limit")
        if isinstance(node, dict):
            stack.extend((item, depth + 1) for pair in node.items() for item in pair)
        elif isinstance(node, list):
            if len(node) > MAX_ARRAY:
                raise ValueError("JSON array limit")
            stack.extend((item, depth + 1) for item in node)
    return value


def profile_mapping(value):
    if not isinstance(value, dict) or not isinstance(value.get("data"), dict):
        raise ValueError("Expected profile data object")
    profile = value["data"]
    for key in PROFILE_FIELDS.intersection(profile):
        if profile[key] is not None and type(profile[key]) is not str:
            raise ValueError("Invalid profile field type")
    return {
        "schema": "ProfileResource",
        "known_fields_present": sorted(PROFILE_FIELDS.intersection(profile)),
        "additional_field_count": len(set(profile).difference(PROFILE_FIELDS)),
        "personal_values_stored": False,
    }


def text_field(node, name, invalid):
    value = node.get(name)
    if type(value) is not str or not value:
        invalid.append(name)
        return None
    return value


def number_details(value, invalid, name):
    if not isinstance(value, JsonNumber):
        invalid.append(name)
        return None
    raw = str(value)
    try:
        number = decimal.Decimal(raw)
        integral = number == number.to_integral_value()
        in_i64 = integral and -(2**63) <= number < 2**63
        nonnegative = number >= 0
    except decimal.InvalidOperation:
        invalid.append(name)
        return None
    return {
        "raw": raw,
        "exponent": "e" in raw.lower(),
        "integral": integral,
        "nonnegative": nonnegative,
        "integer_value": int(number) if in_i64 else None,
    }


def money_details(value, invalid):
    details = number_details(value, invalid, "price")
    if details is None:
        return None
    raw = details["raw"]
    match = re.fullmatch(r"(0|[1-9][0-9]*)(?:\.([0-9]{0,2}))?", raw)
    kop = None
    if match:
        whole = int(raw.split(".", 1)[0])
        fraction = match.group(2) or ""
        kop = whole * 100 + int(fraction.ljust(2, "0") or "0")
        if kop > MAX_KOP:
            kop = None
    return {"raw": raw, "kop": kop, "partsprice_lexical_valid": kop is not None}


def normalized_test_number(value):
    if not value.isascii():
        return None
    normalized = value.replace(" ", "").replace("-", "").upper()
    return normalized or None


def offer_mapping(offer):
    if not isinstance(offer, dict):
        raise ValueError("Offer must be an object")
    invalid = []
    missing = sorted(OFFER_CORE_FIELDS.difference(offer))
    price = money_details(offer.get("price"), invalid) if "price" in offer else None
    quantity = number_details(offer.get("quantity"), invalid, "quantity") if "quantity" in offer else None
    hours = number_details(offer.get("availableInHours"), invalid, "availableInHours") if "availableInHours" in offer else None
    multiplicity = number_details(offer.get("multiplicity"), invalid, "multiplicity") if "multiplicity" in offer else None
    unit = text_field(offer, "unit", invalid) if "unit" in offer else None
    price_list = text_field(offer, "priceListUuid", invalid) if "priceListUuid" in offer else None
    warehouse = text_field(offer, "warehouse", invalid) if "warehouse" in offer else None
    returnable = offer.get("returnable")
    if "returnable" in offer and not isinstance(returnable, bool):
        invalid.append("returnable")
    shape_valid = not missing and not invalid and price["partsprice_lexical_valid"] and quantity["nonnegative"] and hours["nonnegative"] and hours["integral"] and hours["integer_value"] is not None and multiplicity["integral"] and multiplicity["integer_value"] is not None
    return {
        "price": price,
        "quantity": quantity,
        "availableInHours": hours,
        "multiplicity": multiplicity,
        "returnable": returnable if isinstance(returnable, bool) else None,
        "unit": unit,
        "priceListUuid": price_list,
        "warehouse": warehouse,
        "missing_core_fields": missing,
        "invalid_field_types": sorted(set(invalid)),
        "additional_fields": sorted(set(offer).difference(OFFER_FIELDS)),
        "partsprice_shape_valid": shape_valid,
        "currency_basis_confirmed": False,
        "multiplicity_semantics_confirmed": False,
    }


def product_mapping(product, response_key, requested_brand, requested_number):
    if not isinstance(product, dict):
        raise ValueError("Product must be an object")
    invalid = []
    brand = text_field(product, "brand", invalid)
    part_number = text_field(product, "partNumber", invalid)
    title = product.get("title")
    if title is not None and type(title) is not str:
        invalid.append("title")
        title = None
    tax = product.get("tax")
    if tax is not None and not isinstance(tax, JsonNumber):
        invalid.append("tax")
        tax = None
    raw_offers = product.get("offers")
    if not isinstance(raw_offers, list):
        invalid.append("offers")
        raw_offers = []
    offers = [offer_mapping(offer) for offer in raw_offers]
    requested_normalized = normalized_test_number(requested_number)
    offered_normalized = normalized_test_number(part_number) if part_number is not None else None
    raw_number_match = part_number == requested_number
    normalized_match = requested_normalized is not None and offered_normalized == requested_normalized
    brand_match = brand is not None and brand.casefold() == requested_brand.casefold()
    return {
        "response_key": response_key,
        "brand": brand,
        "partNumber": part_number,
        "title": title,
        "tax": str(tax) if tax is not None else None,
        "brand_match": brand_match,
        "raw_number_match": raw_number_match,
        "normalized_number_match": normalized_match,
        "match_candidate": brand_match and normalized_match,
        "offers": offers,
        "offer_count": len(offers),
        "invalid_field_types": sorted(set(invalid)),
        "additional_fields": sorted(set(product).difference(PRODUCT_FIELDS)),
        "product_schema_valid": not invalid,
    }


def offers_mapping(value, brand, number):
    if not isinstance(value, dict):
        raise ValueError("Expected offers response object")
    data = value.get("data")
    if isinstance(data, list):
        entries = [(str(index), product) for index, product in enumerate(data)]
        container = "array"
    elif isinstance(data, dict):
        entries = list(data.items())
        container = "object"
    else:
        raise ValueError("Expected offers data array or object")
    if len(entries) > MAX_PRODUCTS:
        raise ValueError("Response exceeds the documented 100-product limit")
    products = [product_mapping(product, key, brand, number) for key, product in entries]
    offer_count = sum(product["offer_count"] for product in products)
    if offer_count > MAX_OFFERS:
        raise ValueError("Response exceeds the 5000-offer limit")
    matched = [product for product in products if product["match_candidate"]]
    summaries = [{key: product[key] for key in ("response_key", "brand", "partNumber", "title", "brand_match", "raw_number_match", "normalized_number_match", "match_candidate", "offer_count", "invalid_field_types", "additional_fields", "product_schema_valid")} for product in products]
    shape_valid = all(product["product_schema_valid"] and all(offer["partsprice_shape_valid"] for offer in product["offers"]) for product in products)
    exact_response = bool(matched) and all(product["brand_match"] and product["normalized_number_match"] for product in matched)
    return {
        "query": {"brand": brand, "partNumber": number},
        "response_container": container,
        "root_fields": sorted(value),
        "product_count": len(products),
        "offer_count": offer_count,
        "matching_product_count": len(matched),
        "matching_offer_count": sum(product["offer_count"] for product in matched),
        "exact_response_confirmed": exact_response,
        "products": summaries,
        "matched_products": matched,
        "schema_sample": None if matched or not products else products[0],
        "documented_product_limit": MAX_PRODUCTS,
        "product_limit_reached": len(products) == MAX_PRODUCTS,
        "incomplete": len(products) == MAX_PRODUCTS,
        "pagination_confirmed": False,
        "direct_analogs_confirmed": False,
        "other_products_are_analogs": False,
        "partsprice_shape_valid": shape_valid,
        "commercial_mapping_status": "CONFIRMATION_REQUIRED",
        "currency": None,
        "price_basis": None,
        "quantity_semantics_confirmed": False,
        "raw_response_stored": False,
    }


def brands_mapping(value, number):
    if not isinstance(value, dict) or not isinstance(value.get("data"), list):
        raise ValueError("Expected brands data array")
    data = value["data"]
    if len(data) > MAX_PRODUCTS:
        raise ValueError("Response exceeds the documented 100-product limit")
    requested_normalized = normalized_test_number(number)
    candidates = []
    for item in data:
        if not isinstance(item, dict):
            raise ValueError("Brand must be an object")
        invalid = []
        brand = text_field(item, "brand", invalid)
        part_number = text_field(item, "partNumber", invalid)
        original = item.get("partNumberOriginal")
        if original is not None and type(original) is not str:
            invalid.append("partNumberOriginal")
            original = None
        title = item.get("title")
        if title is not None and type(title) is not str:
            invalid.append("title")
            title = None
        normalized = normalized_test_number(part_number) if part_number else None
        original_normalized = normalized_test_number(original) if original else None
        candidates.append({
            "brand": brand,
            "partNumber": part_number,
            "partNumberOriginal": original,
            "title": title,
            "raw_number_match": part_number == number or original == number,
            "normalized_number_match": requested_normalized is not None and (normalized == requested_normalized or original_normalized == requested_normalized),
            "invalid_field_types": sorted(set(invalid)),
            "additional_fields": sorted(set(item).difference({"brand", "partNumber", "partNumberOriginal", "title"})),
        })
    matched = []
    seen = set()
    for candidate in candidates:
        key = (candidate["brand"], candidate["partNumber"])
        if candidate["normalized_number_match"] and candidate["brand"] and not candidate["invalid_field_types"] and key not in seen:
            seen.add(key)
            matched.append(candidate)
    return {
        "query_partNumber": number,
        "root_fields": sorted(value),
        "brand_count": len(candidates),
        "matching_candidate_count": len(matched),
        "matching_candidates": matched,
        "automatic_selection": matched[0] if len(matched) == 1 else None,
        "selection_required": len(matched) > 1,
        "unique_exact_pair_confirmed": len(matched) == 1,
        "schema_valid": all(not candidate["invalid_field_types"] for candidate in candidates),
        "direct_analogs_confirmed": False,
        "other_brands_are_analogs": False,
        "raw_response_stored": False,
    }


def self_test():
    mapped = profile_mapping(checked_json(bytearray(b'{"data":{"name":"private","email":"private@example.invalid","phone":null}}')))
    assert mapped["known_fields_present"] == ["email", "name", "phone"]
    assert "private" not in json.dumps(mapped)
    for invalid in (b'{"data":[]}', b'{"data":{},"data":{}}', b'{"data":{"name":1}}'):
        try:
            profile_mapping(checked_json(bytearray(invalid)))
            raise AssertionError("Invalid profile was accepted")
        except ValueError:
            pass
    fixture = b'{"data":{"1":{"brand":"LUK","partNumber":"620 3166-00","title":"Test","tax":20,"offers":[{"price":1234.56,"quantity":2,"availableInHours":24,"multiplicity":1,"returnable":true,"unit":"pcs","priceListUuid":"25","warehouse":"Test","unknownField":"private"}]}}}'
    offers = offers_mapping(checked_json(bytearray(fixture)), "LUK", "620316600")
    assert offers["exact_response_confirmed"] and offers["matching_offer_count"] == 1
    offer = offers["matched_products"][0]["offers"][0]
    assert offer["price"]["kop"] == 123456 and offer["quantity"]["integer_value"] == 2
    assert offer["additional_fields"] == ["unknownField"]
    assert "private" not in json.dumps(offers)
    exponent = offers_mapping(checked_json(bytearray(b'{"data":[{"brand":"LUK","partNumber":"620316600","offers":[{"price":1e2,"quantity":1,"availableInHours":0,"multiplicity":1,"unit":"pcs","priceListUuid":"1","warehouse":"W"}]}]}')), "LUK", "620316600")
    assert exponent["matched_products"][0]["offers"][0]["price"]["kop"] is None
    assert not exponent["partsprice_shape_valid"]
    brands = brands_mapping(checked_json(bytearray(b'{"data":[{"brand":"LUK","partNumber":"620316600","partNumberOriginal":"620 3166 00","title":"Test"}]}')), "620316600")
    assert brands["unique_exact_pair_confirmed"] and brands["automatic_selection"]["brand"] == "LUK"
    ambiguous = brands_mapping(checked_json(bytearray(b'{"data":[{"brand":"A","partNumber":"620316600"},{"brand":"B","partNumber":"620 3166-00"}]}')), "620316600")
    assert ambiguous["selection_required"] and ambiguous["automatic_selection"] is None
    deep = b'{"data":' + b'[' * MAX_DEPTH + b'0' + b']' * MAX_DEPTH + b'}'
    try:
        checked_json(bytearray(deep))
        raise AssertionError("Excessive JSON depth was accepted")
    except ValueError:
        pass
    print(json.dumps({"status": "PASS", "self_test": True, "network_calls": 0}))


def run_adapter(args):
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    exe = args.adapter_exe.resolve()
    test_directory = args.test_directory.resolve()
    if not exe.is_file() or not test_directory.is_absolute():
        raise SystemExit("adapter-exe must exist and test-directory must be absolute")
    if test_directory.exists():
        raise SystemExit(f"Refusing to reuse adapter test directory: {test_directory}")
    if not args.brand or not args.number:
        raise SystemExit("adapter requires --brand and --number")
    test_directory.mkdir(parents=True)
    try:
        source = sqlite3.connect(f"file:{args.database.resolve().as_posix()}?mode=ro", uri=True)
        destination = sqlite3.connect(test_directory / "partsprice.db")
        try:
            source.execute("PRAGMA query_only=ON")
            if source.execute("PRAGMA quick_check").fetchone()[0] != "ok":
                raise RuntimeError("Working database failed quick_check")
            source.backup(destination)
            if destination.execute("PRAGMA quick_check").fetchone()[0] != "ok":
                raise RuntimeError("Adapter database copy failed quick_check")
        finally:
            destination.close()
            source.close()
        process = subprocess.run(
            [str(exe), "--r2-t06-autorus", str(test_directory), args.brand, args.number],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=45,
            check=False,
        )
        stdout = process.stdout.decode("utf-8-sig")
        if process.returncode != 0:
            raise RuntimeError(f"Production adapter exited {process.returncode}: {process.stderr.decode('utf-8', errors='replace')}")
        report = json.loads(stdout)
        if (
            report.get("status") != "PASS"
            or report.get("query_brand") != args.brand
            or report.get("query_number") != args.number
            or not report.get("search_exact")
            or not report.get("selection_required")
            or report.get("logical_operations") != 3
            or report.get("network_calls") != 3
            or report.get("retries") != 0
            or report.get("redirects") != 0
            or report.get("secret_stored")
            or report.get("personal_data_stored")
            or report.get("raw_response_stored")
            or not report.get("rows")
            or report.get("row_count") != len(report["rows"])
            or len(report.get("calls", [])) != 3
            or sum(call["requests"] for call in report["calls"]) != 3
        ):
            raise RuntimeError("Production adapter evidence failed validation")
        report["checked_utc"] = datetime.datetime.now(datetime.UTC).isoformat()
        report["executable"] = {
            "path": str(exe),
            "size_bytes": exe.stat().st_size,
            "sha256": hashlib.sha256(exe.read_bytes()).hexdigest().upper(),
        }
        report["test_database_copy"] = "disposable SQLite backup; DPAPI ciphertext only"
        output.parent.mkdir(parents=True, exist_ok=True)
        with output.open("x", encoding="utf-8") as file:
            json.dump(report, file, ensure_ascii=False, indent=2)
    finally:
        shutil.rmtree(test_directory)
    print(json.dumps({"status": "PASS", "operation": "PartsPrice production adapter", "query": f"{args.brand} {args.number}", "row_count": report["row_count"], "network_calls": report["network_calls"], "retries": report["retries"], "test_directory_removed": not test_directory.exists(), "output": str(output)}, ensure_ascii=True))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--operation", choices=("profile", "offers", "brands", "adapter"))
    parser.add_argument("--database", type=Path, default=Path(os.environ.get("LOCALAPPDATA", "")) / "PartsPrice" / "partsprice.db")
    parser.add_argument("--adapter-exe", type=Path)
    parser.add_argument("--test-directory", type=Path)
    parser.add_argument("--brand")
    parser.add_argument("--number")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if args.operation == "adapter":
        if not args.adapter_exe or not args.test_directory or not args.output:
            parser.error("adapter requires --adapter-exe, --test-directory and --output")
        run_adapter(args)
        return
    if not args.operation or not args.output:
        parser.error("--operation and --output are required")
    if args.operation in ("offers", "brands") and (not args.number or len(args.number) > 100 or any(ord(character) < 32 for character in args.number)):
        parser.error("offers/brands requires valid --number up to 100 characters")
    if args.operation == "offers" and (not args.brand or len(args.brand) > 100 or any(ord(character) < 32 for character in args.brand)):
        parser.error("offers requires valid --brand up to 100 characters")
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    started = time.monotonic()
    token = load_token(args.database)
    payload = None
    authorization = bytearray()
    request_body = None
    connection = None
    try:
        if not token or any(byte < 33 or byte > 126 for byte in token):
            raise ValueError("The saved token is empty or contains invalid characters")
        authorization.extend(b"Bearer ")
        authorization.extend(token)
        if args.operation == "offers":
            method = "POST"
            path = OFFERS_PATH
            request_body = bytearray(json.dumps({"products": [{"brand": args.brand, "partNumber": args.number}]}, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
        elif args.operation == "brands":
            method = "POST"
            path = BRANDS_PATH
            request_body = bytearray(json.dumps({"partNumber": args.number}, ensure_ascii=False, separators=(",", ":")).encode("utf-8"))
        else:
            method = "GET"
            path = PROFILE_PATH
        context = ssl.create_default_context()
        context.minimum_version = ssl.TLSVersion.TLSv1_2
        context.check_hostname = True
        context.verify_mode = ssl.CERT_REQUIRED
        connection = http.client.HTTPSConnection(HOST, 443, timeout=max(0.001, DEADLINE_SECONDS - (time.monotonic() - started)), context=context)
        headers = {"Authorization": authorization, "Accept": "application/json", "Accept-Encoding": "identity", "Connection": "close"}
        if request_body is not None:
            headers["Content-Type"] = "application/json; charset=utf-8"
        connection.request(method, path, body=request_body, headers=headers)
        response = connection.getresponse()
        response.timeout = max(0.001, DEADLINE_SECONDS - (time.monotonic() - started))
        payload = bytearray(response.read(MAX_RESPONSE + 1))
        content_type = response.getheader("Content-Type")
        if response.status != 200:
            raise ValueError(f"Read-only request rejected with HTTP {response.status}")
        if content_type is None or content_type.split(";", 1)[0].strip().lower() != "application/json":
            raise ValueError("Unexpected response Content-Type")
        parsed = checked_json(payload)
        if args.operation == "offers":
            mapping = offers_mapping(parsed, args.brand, args.number)
            report_status = "PASS" if mapping["exact_response_confirmed"] and mapping["matching_offer_count"] and mapping["partsprice_shape_valid"] else "NO_MATCH" if not mapping["exact_response_confirmed"] else "SCHEMA_REVIEW_REQUIRED"
        elif args.operation == "brands":
            mapping = brands_mapping(parsed, args.number)
            report_status = "PASS" if mapping["unique_exact_pair_confirmed"] and mapping["schema_valid"] else "SELECTION_REQUIRED" if mapping["selection_required"] else "NO_MATCH" if not mapping["matching_candidate_count"] else "SCHEMA_REVIEW_REQUIRED"
        else:
            mapping = profile_mapping(parsed)
            report_status = "PASS"
        if time.monotonic() - started >= DEADLINE_SECONDS:
            raise TimeoutError("Common monotonic deadline expired during parsing")
        report_key = {"offers": "offers", "brands": "brands", "profile": "profile"}[args.operation]
        report = {
            "status": report_status,
            "operation": f"{method} {path}",
            "checked_utc": datetime.datetime.now(datetime.UTC).isoformat(),
            "http_status": response.status,
            "content_type": content_type,
            "network_calls": 1,
            "retries": 0,
            "redirects": 0,
            "cookies": False,
            "certificate_hostname_validation": True,
            "credentials_profile": "AUTORUS_KEY",
            "secret_stored": False,
            "personal_data_stored": False,
            "response_bytes": len(payload),
            "elapsed_ms": round((time.monotonic() - started) * 1000, 3),
            report_key: mapping,
        }
        output.parent.mkdir(parents=True, exist_ok=True)
        with output.open("x", encoding="utf-8") as file:
            json.dump(report, file, ensure_ascii=False, indent=2)
        summary = {"status": report["status"], "operation": report["operation"], "http_status": response.status, "network_calls": 1, "personal_data_stored": False, "output": str(output)}
        if args.operation == "offers":
            summary.update({"product_count": mapping["product_count"], "offer_count": mapping["offer_count"], "matching_product_count": mapping["matching_product_count"], "matching_offer_count": mapping["matching_offer_count"], "commercial_mapping_status": mapping["commercial_mapping_status"]})
        elif args.operation == "brands":
            summary.update({"brand_count": mapping["brand_count"], "matching_candidate_count": mapping["matching_candidate_count"], "unique_exact_pair_confirmed": mapping["unique_exact_pair_confirmed"], "selection_required": mapping["selection_required"]})
        print(json.dumps(summary, ensure_ascii=True))
    finally:
        authorization[:] = b"\0" * len(authorization)
        token[:] = b"\0" * len(token)
        if request_body is not None:
            request_body[:] = b"\0" * len(request_body)
        if payload is not None:
            payload[:] = b"\0" * len(payload)
        if connection is not None:
            connection.close()


if __name__ == "__main__":
    main()
