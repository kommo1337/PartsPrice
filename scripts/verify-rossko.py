from pathlib import Path
import argparse
import ctypes
from ctypes import wintypes
import datetime
import hashlib
import io
import json
import os
import re
import shutil
import ssl
import subprocess
import sys
import time
import xml.etree.ElementTree as ET
import http.client
import sqlite3

HOST = "api.rossko.ru"
MAX_RESPONSE = 16 * 1024 * 1024
MAX_TEXT = 16 * 1024
MAX_DEPTH = 64
DEADLINE_SECONDS = 15
ROSSKO_NAMESPACES = {"http://api.rossko.ru/", "https://api.rossko.ru/"}
SOAP_NAMESPACE = "http://schemas.xmlsoap.org/soap/envelope/"


class DataBlob(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("data", ctypes.POINTER(ctypes.c_byte))]


def local_name(tag):
    return tag.rsplit("}", 1)[-1]


def namespace(tag):
    return tag[1:].split("}", 1)[0] if tag.startswith("{") else ""


def children(node, name):
    return [child for child in node if local_name(child.tag) == name]


def child(node, name):
    values = children(node, name)
    if len(values) != 1:
        raise ValueError(f"Expected one {name}")
    return values[0]


def optional_child(node, name):
    values = children(node, name)
    if len(values) > 1:
        raise ValueError(f"Expected at most one {name}")
    return values[0] if values else None


def field(node, name, required=True):
    value = optional_child(node, name)
    if value is None:
        if required:
            raise ValueError(f"Missing {name}")
        return None
    text = value.text or ""
    if len(text.encode("utf-8")) > MAX_TEXT:
        raise ValueError(f"Text limit exceeded: {name}")
    return text


def success_field(node):
    values = [item for item in node if local_name(item.tag).lower() == "success"]
    if len(values) != 1 or (values[0].text or "").lower() not in {"true", "false"}:
        raise ValueError("Invalid success field")
    return (values[0].text or "").lower() == "true"


def parse_xml(body):
    if len(body) > MAX_RESPONSE:
        raise ValueError("Response exceeds 16 MiB")
    upper = body.upper()
    if b"<!DOCTYPE" in upper or b"<!ENTITY" in upper:
        raise ValueError("DTD and external entities are forbidden")
    depth = 0
    for event, _ in ET.iterparse(io.BytesIO(body), events=("start", "end")):
        depth += 1 if event == "start" else -1
        if depth > MAX_DEPTH or depth < 0:
            raise ValueError("XML depth limit")
    if depth != 0:
        raise ValueError("Malformed XML")
    root = ET.fromstring(body)
    if local_name(root.tag) != "Envelope" or namespace(root.tag) != SOAP_NAMESPACE:
        raise ValueError("Unexpected SOAP envelope")
    return root


def response_result(body, operation, result_name):
    root = parse_xml(body)
    response = child(child(root, "Body"), f"{operation}Response")
    result = child(response, result_name)
    response_namespace = namespace(response.tag)
    if response_namespace not in ROSSKO_NAMESPACES:
        raise ValueError("Unexpected Rossko namespace")
    return result, response_namespace


def metadata(operation, response, response_namespace, started):
    return {
        "operation": operation,
        "http_status": response.status,
        "content_type": response.getheader("Content-Type"),
        "response_namespace": response_namespace,
        "elapsed_ms": round((time.monotonic() - started) * 1000, 3),
        "network_calls": 1,
        "retries": 0,
        "redirects": 0,
        "cookies": False,
        "certificate_hostname_validation": True,
    }


def parse_checkout(body):
    result, response_namespace = response_result(body, "GetCheckoutDetails", "CheckoutDetailsResult")
    success = success_field(result)
    deliveries = []
    delivery_parent = optional_child(result, "DeliveryType")
    if delivery_parent is not None:
        for delivery in children(delivery_parent, "delivery"):
            deliveries.append({"id": field(delivery, "id"), "name": field(delivery, "name")})
    addresses = []
    address_parent = optional_child(result, "DeliveryAddress")
    if address_parent is not None:
        for address in children(address_parent, "address"):
            delivery_ids = []
            delivery = optional_child(address, "Delivery")
            if delivery is not None:
                ids = optional_child(delivery, "ids")
                if ids is not None:
                    delivery_ids = [(item.text or "") for item in children(ids, "id")]
            addresses.append({"id": field(address, "id"), "city": field(address, "city", False), "delivery_ids": delivery_ids})
    return {
        "success": success,
        "message_present": optional_child(result, "message") is not None,
        "deliveries": deliveries,
        "addresses": addresses,
    }, response_namespace


def select_checkout(checkout, city):
    delivery_by_id = {item["id"]: item["name"] for item in checkout["deliveries"]}
    candidates = []
    for address in checkout["addresses"]:
        if (address["city"] or "").strip().casefold() != city.strip().casefold():
            continue
        for delivery_id in address["delivery_ids"]:
            name = delivery_by_id.get(delivery_id, "")
            if "достав" in name.casefold() and "самовывоз" not in name.casefold():
                candidates.append({"delivery_id": delivery_id, "delivery_name": name, "address_id": address["id"], "city": address["city"]})
    return candidates


def stock_mapping(stock):
    return {
        "id": field(stock, "id"),
        "price": field(stock, "price"),
        "count": field(stock, "count"),
        "multiplicity": field(stock, "multiplicity"),
        "type": field(stock, "type"),
        "delivery": field(stock, "delivery"),
        "extra": field(stock, "extra", False),
        "description_present": optional_child(stock, "description") is not None,
        "deliveryStart": field(stock, "deliveryStart", False),
        "deliveryEnd": field(stock, "deliveryEnd", False),
    }


def part_mapping(part):
    stocks_parent = optional_child(part, "stocks")
    stocks = [] if stocks_parent is None else [stock_mapping(stock) for stock in children(stocks_parent, "stock")]
    return {
        "guid": field(part, "guid"),
        "brand": field(part, "brand"),
        "partnumber": field(part, "partnumber"),
        "name": field(part, "name"),
        "stocks": stocks,
    }


def parse_search(body):
    result, response_namespace = response_result(body, "GetSearch", "SearchResult")
    success = success_field(result)
    parts = []
    crosses = []
    parts_parent = optional_child(result, "PartsList")
    if parts_parent is not None:
        for part in children(parts_parent, "Part"):
            parts.append(part_mapping(part))
            crosses_parent = optional_child(part, "crosses")
            if crosses_parent is not None:
                crosses.extend(part_mapping(cross) for cross in children(crosses_parent, "Part"))
    return {
        "success": success,
        "message_present": optional_child(result, "message") is not None,
        "query_text": field(result, "Text", False),
        "parts": parts,
        "direct_crosses": crosses,
        "parts_count": len(parts),
        "direct_crosses_count": len(crosses),
        "parts_limit_80_reached": len(parts) >= 80,
        "nested_crosses_expanded": False,
    }, response_namespace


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
        if not output.data or output.size == 0:
            raise ValueError("DPAPI returned an empty secret")
        return bytearray(ctypes.string_at(output.data, output.size))
    finally:
        if output.data:
            ctypes.memset(output.data, 0, output.size)
            kernel32.LocalFree(output.data)


def load_keys(database):
    connection = sqlite3.connect(f"file:{database.resolve().as_posix()}?mode=ro", uri=True)
    try:
        keys = []
        for profile in ("ROSSKO_KEY1", "ROSSKO_KEY2"):
            row = connection.execute("SELECT ciphertext FROM protected_secrets WHERE profile_id=?", (profile,)).fetchone()
            if row is None:
                raise ValueError(f"DPAPI profile is missing: {profile}")
            keys.append(dpapi_unprotect(row[0]))
        return keys
    finally:
        connection.close()


def xml_text(value):
    text = bytes(value).decode("utf-8")
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def soap_body(operation, key1, key2, parameters):
    fields = f"<ros:KEY1>{xml_text(key1)}</ros:KEY1><ros:KEY2>{xml_text(key2)}</ros:KEY2>"
    for name, value in parameters:
        fields += f"<ros:{name}>{xml_text(value)}</ros:{name}>"
    return bytearray(f'<?xml version="1.0" encoding="utf-8"?><soapenv:Envelope xmlns:soapenv="{SOAP_NAMESPACE}" xmlns:ros="https://api.rossko.ru/"><soapenv:Header/><soapenv:Body><ros:{operation}>{fields}</ros:{operation}></soapenv:Body></soapenv:Envelope>'.encode("utf-8"))


class Probe:
    def __init__(self):
        self.started = time.monotonic()

    def remaining(self):
        left = DEADLINE_SECONDS - (time.monotonic() - self.started)
        if left <= 0:
            raise TimeoutError("Common monotonic deadline expired")
        return left

    def call(self, operation, body):
        context = ssl.create_default_context()
        context.minimum_version = ssl.TLSVersion.TLSv1_2
        context.check_hostname = True
        context.verify_mode = ssl.CERT_REQUIRED
        connection = http.client.HTTPSConnection(HOST, 443, timeout=max(0.001, self.remaining()), context=context)
        path = f"/service/v2.1/{operation}"
        started = time.monotonic()
        try:
            connection.request("POST", path, body=body, headers={
                "Content-Type": "text/xml; charset=utf-8",
                "SOAPAction": f'"https://{HOST}{path}"',
                "Accept-Encoding": "identity",
                "Connection": "close",
            })
            response = connection.getresponse()
            response.timeout = max(0.001, self.remaining())
            payload = bytearray(response.read(MAX_RESPONSE + 1))
            if len(payload) > MAX_RESPONSE:
                raise ValueError("Response exceeds 16 MiB")
            return response, payload, started
        finally:
            connection.close()


def write_report(output, report):
    output.parent.mkdir(parents=True, exist_ok=True)
    if output.exists():
        raise FileExistsError(f"Refusing to overwrite evidence: {output}")
    output.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    summary = {"status": report["status"], "operation": report["operation"], "http_status": report["http_status"], "network_calls": report["network_calls"], "output": str(output)}
    if "search" in report:
        summary["parts_count"] = report["search"]["parts_count"]
        summary["direct_crosses_count"] = report["search"]["direct_crosses_count"]
    if "delivery_candidates" in report:
        summary["delivery_candidates"] = report["delivery_candidates"]
    print(json.dumps(summary, ensure_ascii=True))


def self_test():
    checkout_xml = b'''<?xml version="1.0"?><SOAP-ENV:Envelope xmlns:SOAP-ENV="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ns1="http://api.rossko.ru/"><SOAP-ENV:Body><ns1:GetCheckoutDetailsResponse><ns1:CheckoutDetailsResult><ns1:success>true</ns1:success><ns1:DeliveryType><ns1:delivery><ns1:id>1</ns1:id><ns1:name>\xd0\xa1\xd0\xb0\xd0\xbc\xd0\xbe\xd0\xb2\xd1\x8b\xd0\xb2\xd0\xbe\xd0\xb7</ns1:name></ns1:delivery><ns1:delivery><ns1:id>2</ns1:id><ns1:name>\xd0\x9a\xd1\x83\xd1\x80\xd1\x8c\xd0\xb5\xd1\x80\xd1\x81\xd0\xba\xd0\xb0\xd1\x8f \xd0\xb4\xd0\xbe\xd1\x81\xd1\x82\xd0\xb0\xd0\xb2\xd0\xba\xd0\xb0</ns1:name></ns1:delivery></ns1:DeliveryType><ns1:DeliveryAddress><ns1:address><ns1:id>10</ns1:id><ns1:city>\xd0\x9c\xd0\xbe\xd1\x81\xd0\xba\xd0\xb2\xd0\xb0</ns1:city><ns1:street>hidden</ns1:street><ns1:Delivery><ns1:ids><ns1:id>2</ns1:id></ns1:ids></ns1:Delivery></ns1:address></ns1:DeliveryAddress></ns1:CheckoutDetailsResult></ns1:GetCheckoutDetailsResponse></SOAP-ENV:Body></SOAP-ENV:Envelope>'''
    checkout, namespace_value = parse_checkout(checkout_xml)
    candidates = select_checkout(checkout, "Москва")
    assert namespace_value == "http://api.rossko.ru/"
    assert candidates == [{"delivery_id": "2", "delivery_name": "Курьерская доставка", "address_id": "10", "city": "Москва"}]
    assert "street" not in json.dumps(checkout)
    search_xml = b'''<?xml version="1.0"?><SOAP-ENV:Envelope xmlns:SOAP-ENV="http://schemas.xmlsoap.org/soap/envelope/" xmlns:ns1="https://api.rossko.ru/"><SOAP-ENV:Body><ns1:GetSearchResponse><ns1:SearchResult><ns1:Success>true</ns1:Success><ns1:Text>SUFIX FB3119</ns1:Text><ns1:PartsList><ns1:Part><ns1:guid>TEST-GUID</ns1:guid><ns1:brand>SUFIX</ns1:brand><ns1:partnumber>FB3119</ns1:partnumber><ns1:name>Test part</ns1:name><ns1:stocks><ns1:stock><ns1:id>TEST-STOCK</ns1:id><ns1:price>123.45</ns1:price><ns1:count>2</ns1:count><ns1:multiplicity>1</ns1:multiplicity><ns1:type>0</ns1:type><ns1:delivery>1</ns1:delivery></ns1:stock></ns1:stocks><ns1:crosses><ns1:Part><ns1:guid>TEST-CROSS</ns1:guid><ns1:brand>TEST</ns1:brand><ns1:partnumber>CROSS-1</ns1:partnumber><ns1:name>Cross</ns1:name></ns1:Part></ns1:crosses></ns1:Part></ns1:PartsList></ns1:SearchResult></ns1:GetSearchResponse></SOAP-ENV:Body></SOAP-ENV:Envelope>'''
    search, _ = parse_search(search_xml)
    assert search["parts_count"] == 1 and search["direct_crosses_count"] == 1
    try:
        parse_xml(b"<!DOCTYPE x [<!ENTITY e SYSTEM 'https://invalid/'>]><x/>")
        raise AssertionError("DTD was accepted")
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
    test_directory.mkdir(parents=True)
    try:
        subprocess.run([str(exe), "--r0-t07-init", str(test_directory)], check=True, capture_output=True, timeout=30)
        source = sqlite3.connect(f"file:{args.database.resolve().as_posix()}?mode=ro", uri=True)
        target = sqlite3.connect(test_directory / "partsprice.db")
        try:
            source.execute("PRAGMA query_only=ON")
            target.execute("PRAGMA foreign_keys=ON")
            target.execute("BEGIN IMMEDIATE")
            for profile in ("ROSSKO_KEY1", "ROSSKO_KEY2"):
                row = source.execute("SELECT id,secret_type,profile_id,ciphertext FROM protected_secrets WHERE profile_id=?", (profile,)).fetchone()
                if row is None:
                    raise RuntimeError(f"Missing DPAPI profile: {profile}")
                target.execute("INSERT INTO protected_secrets(id,secret_type,profile_id,ciphertext) VALUES(?,?,?,?)", row)
            if target.execute("UPDATE sources SET credentials_profile='ROSSKO_KEY1',state='Не проверен' WHERE supplier='Rossko' AND source_type='ONLINE_API'").rowcount != 1:
                raise RuntimeError("Rossko source was not linked")
            target.commit()
            if target.execute("PRAGMA quick_check").fetchone()[0] != "ok" or target.execute("PRAGMA foreign_key_check").fetchall():
                raise RuntimeError("Adapter database failed integrity checks")
        finally:
            target.close()
            source.close()
        process = subprocess.run(
            [str(exe), "--r2-t06-rossko", str(test_directory), args.number],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=45,
            check=False,
        )
        stdout = process.stdout.decode("utf-8-sig")
        if process.returncode != 0:
            raise RuntimeError(f"Production Rossko adapter exited {process.returncode}: {process.stderr.decode('utf-8', errors='replace')}")
        report = json.loads(stdout)
        if (
            report.get("status") != "PASS"
            or report.get("query_number") != args.number
            or report.get("delivery_id") != "000000002"
            or report.get("address_id") != "254889"
            or not report.get("search_exact")
            or not report.get("direct_analogs")
            or report.get("search_analog_number")
            or report.get("nested_crosses_expanded")
            or report.get("logical_operations") != 2
            or report.get("network_calls") != 2
            or report.get("retries") != 0
            or report.get("redirects") != 0
            or report.get("secret_stored")
            or report.get("personal_data_stored")
            or report.get("raw_response_stored")
            or not report.get("rows")
            or not report.get("links")
            or report.get("row_count") != len(report["rows"])
            or report.get("link_count") != len(report["links"])
            or len(report.get("calls", [])) != 2
            or sum(call["requests"] for call in report["calls"]) != 2
        ):
            raise RuntimeError("Production Rossko evidence failed validation")
        report["checked_utc"] = datetime.datetime.now(datetime.UTC).isoformat()
        report["executable"] = {
            "path": str(exe),
            "size_bytes": exe.stat().st_size,
            "sha256": hashlib.sha256(exe.read_bytes()).hexdigest().upper(),
        }
        report["test_database_copy"] = "fresh schema and two DPAPI ciphertext profiles; working draft not copied"
        output.parent.mkdir(parents=True, exist_ok=True)
        with output.open("x", encoding="utf-8") as file:
            json.dump(report, file, ensure_ascii=False, indent=2)
    finally:
        shutil.rmtree(test_directory)
    print(json.dumps({"status": "PASS", "operation": "PartsPrice production Rossko adapter", "query": args.number, "row_count": report["row_count"], "link_count": report["link_count"], "network_calls": report["network_calls"], "retries": report["retries"], "test_directory_removed": not test_directory.exists(), "output": str(output)}, ensure_ascii=True))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--operation", choices=("checkout", "search", "adapter"))
    parser.add_argument("--database", type=Path, default=Path(os.environ.get("LOCALAPPDATA", "")) / "PartsPrice" / "partsprice.db")
    parser.add_argument("--adapter-exe", type=Path)
    parser.add_argument("--test-directory", type=Path)
    parser.add_argument("--city", default="Москва")
    parser.add_argument("--delivery-id")
    parser.add_argument("--address-id")
    parser.add_argument("--brand", default="SUFIX")
    parser.add_argument("--number", default="FB3119")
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
    if args.operation == "search" and (not args.delivery_id or not args.address_id):
        parser.error("search requires --delivery-id and --address-id")
    output = args.output.resolve()
    if output.exists():
        raise SystemExit(f"Refusing to overwrite evidence: {output}")
    keys = load_keys(args.database)
    probe = Probe()
    operation = "GetCheckoutDetails" if args.operation == "checkout" else "GetSearch"
    parameters = [] if args.operation == "checkout" else [("text", f"{args.brand} {args.number}".encode()), ("delivery_id", args.delivery_id.encode()), ("address_id", args.address_id.encode())]
    body = soap_body(operation, keys[0], keys[1], parameters)
    for key in keys:
        key[:] = b"\0" * len(key)
    payload = None
    try:
        response, payload, started = probe.call(operation, body)
        if args.operation == "checkout":
            parsed, response_namespace = parse_checkout(payload)
            candidates = select_checkout(parsed, args.city)
            status = "PASS" if parsed["success"] and len(candidates) == 1 else "SELECTION_REQUIRED" if parsed["success"] else "ACCESS_OR_OPERATION_REJECTED"
            report = {"status": status, "checked_utc": datetime.datetime.now(datetime.UTC).isoformat(), "checkout": parsed, "delivery_candidates": candidates}
        else:
            parsed, response_namespace = parse_search(payload)
            status = "PASS" if parsed["success"] else "ACCESS_OR_OPERATION_REJECTED"
            report = {"status": status, "checked_utc": datetime.datetime.now(datetime.UTC).isoformat(), "search": parsed}
        report.update(metadata(operation, response, response_namespace, started))
        report["sensitive_fields_stored"] = False
        write_report(output, report)
    finally:
        body[:] = b"\0" * len(body)
        if payload is not None:
            payload[:] = b"\0" * len(payload)
        for key in keys:
            key[:] = b"\0" * len(key)


if __name__ == "__main__":
    main()
