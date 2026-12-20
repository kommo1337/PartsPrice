[CmdletBinding()]
param(
    [string]$ArtifactName = "r0-t04",
    [switch]$IncludeR2
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$artifactDir = Join-Path $root ("artifacts\" + $ArtifactName)
$controlDir = Join-Path $artifactDir "https-control"
$certDir = Join-Path $controlDir "certificates"
$exe = Join-Path $root "target\x86_64-pc-windows-msvc\release\PartsPrice.exe"
New-Item -ItemType Directory -Force -Path $artifactDir | Out-Null
if (Test-Path $controlDir) {
    throw "The HTTPS control directory already exists: $controlDir"
}
New-Item -ItemType Directory -Force -Path $certDir | Out-Null
$openssl = Join-Path ${env:ProgramFiles} "Git\mingw64\bin\openssl.exe"
if (-not (Test-Path $openssl)) { throw "Git OpenSSL was not found: $openssl" }
$opensslLog = Join-Path $controlDir "openssl.txt"
$serverOut = Join-Path $controlDir "server-output.txt"
$serverErr = Join-Path $controlDir "server-error.txt"

function Invoke-OpenSsl {
    param([string[]]$Arguments)
    $oldPreference = $ErrorActionPreference
    $oldConfig = $env:OPENSSL_CONF
    try {
        $ErrorActionPreference = "Continue"
        $env:OPENSSL_CONF = $null
        $output = & $openssl @Arguments 2>&1
        $exitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $oldPreference
        $env:OPENSSL_CONF = $oldConfig
    }
    $output | Out-File -FilePath $opensslLog -Append -Encoding utf8
    if ($exitCode -ne 0) {
        throw "OpenSSL failed: $($Arguments -join ' ')`n$output"
    }
}

Push-Location $certDir
try {
    Invoke-OpenSsl @("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "1", "-sha256", "-subj", "/CN=PartsPrice R0-T04 Test CA", "-addext", "basicConstraints=critical,CA:TRUE", "-addext", "keyUsage=critical,keyCertSign,cRLSign")
    $serverConfig = @"
[req]
prompt=no
distinguished_name=dn
req_extensions=server
[dn]
CN=localhost
[server]
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=DNS:localhost
"@
    $serverConfig | Set-Content -Path "server.cnf" -Encoding ASCII
    $wrongConfig = $serverConfig.Replace("CN=localhost", "CN=wrong-host.invalid").Replace("subjectAltName=DNS:localhost", "subjectAltName=DNS:wrong-host.invalid")
    $wrongConfig | Set-Content -Path "wrong.cnf" -Encoding ASCII
    Invoke-OpenSsl @("req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout", "valid.key", "-out", "valid.csr", "-config", "server.cnf")
    Invoke-OpenSsl @("x509", "-req", "-in", "valid.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "valid.pem", "-days", "1", "-sha256", "-extfile", "server.cnf", "-extensions", "server")
    Invoke-OpenSsl @("req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout", "wrong_host.key", "-out", "wrong_host.csr", "-config", "wrong.cnf")
    Invoke-OpenSsl @("x509", "-req", "-in", "wrong_host.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "wrong_host.pem", "-days", "1", "-sha256", "-extfile", "wrong.cnf", "-extensions", "server")
    Invoke-OpenSsl @("req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout", "expired.key", "-out", "expired.csr", "-config", "server.cnf")
    New-Item -ItemType Directory -Force -Path "newcerts" | Out-Null
    "" | Set-Content -Path "index.txt" -NoNewline -Encoding ASCII
    "1000" | Set-Content -Path "serial" -NoNewline -Encoding ASCII
    $prefix = $certDir.Replace("\", "/")
    $caConfig = @"
[ca]
default_ca=local
[local]
database=$prefix/index.txt
new_certs_dir=$prefix/newcerts
serial=$prefix/serial
private_key=$prefix/ca.key
certificate=$prefix/ca.pem
default_md=sha256
default_days=1
policy=policy
x509_extensions=server
unique_subject=no
[policy]
commonName=supplied
[server]
basicConstraints=critical,CA:FALSE
keyUsage=critical,digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=DNS:localhost
"@
    $caConfig | Set-Content -Path "expired-ca.cnf" -Encoding ASCII
    Invoke-OpenSsl @("ca", "-config", "expired-ca.cnf", "-in", "expired.csr", "-out", "expired.pem", "-batch", "-notext", "-startdate", "20200101000000Z", "-enddate", "20210101000000Z")
    Invoke-OpenSsl @("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "self_signed.key", "-out", "self_signed.pem", "-days", "1", "-sha256", "-subj", "/CN=localhost", "-addext", "basicConstraints=critical,CA:FALSE", "-addext", "extendedKeyUsage=serverAuth", "-addext", "subjectAltName=DNS:localhost")
}
finally {
    Pop-Location
}

$server = $null
$trustedCertificate = $null
$trustAdded = $false
$trustRemoved = $false
$script:results = @()
$script:peakPrivateBytes = [uint64]0

function Get-Requests {
    $statePath = Join-Path $controlDir "requests.json"
    if (-not (Test-Path $statePath)) { return @() }
    return @((Get-Content $statePath -Raw | ConvertFrom-Json).requests)
}

function Get-RequestCount {
    param([string]$Role, [string]$Path)
    return @(Get-Requests | Where-Object { $_.role -eq $Role -and $_.path -like $Path }).Count
}

function Invoke-Case {
    param(
        [string]$Name,
        [string]$Url,
        [int]$DeadlineMs,
        [bool]$TestHeaders,
        [string]$ExpectedCode,
        [int]$ExpectedRequests,
        [string]$Role = "valid",
        [string]$CountPath = "",
        [string]$Mode = "R0"
    )
    if (-not $CountPath) { $CountPath = ([Uri]$Url).AbsolutePath }
    $before = Get-RequestCount $Role $CountPath
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $exe
    $info.Arguments = switch ($Mode) {
        "R2Get" { "--r2-t02-read `"$Url`" $DeadlineMs" }
        "R2Post" { "--r2-t02-read `"$Url`" $DeadlineMs --post-read-only" }
        "R2Cancel" { "--r2-t02-cancel `"$Url`" 50" }
        "R2RetryCancel" { "--r2-t02-cancel `"$Url`" 4000" }
        "R2SupplierRetry" { "--r2-t06-retry `"$Url`"" }
        default { "--r0-t04 `"$Url`" $DeadlineMs" + $(if ($TestHeaders) { " --test-headers" } else { "" }) }
    }
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $info
    $process.Start() | Out-Null
    $peak = [uint64]0
    while (-not $process.WaitForExit(20)) {
        $process.Refresh()
        $peak = [Math]::Max($peak, [uint64]$process.PrivateMemorySize64)
        if ($peak -gt 96MB) { $process.Kill(); throw "Transport memory exceeded 96 MiB in $Name" }
        if ($process.StartTime -lt [DateTime]::Now.AddSeconds(-40)) { $process.Kill(); throw "Transport case timed out: $Name" }
    }
    $process.WaitForExit()
    $process.Refresh()
    $peak = [Math]::Max($peak, [uint64]$process.PrivateMemorySize64)
    $script:peakPrivateBytes = [Math]::Max($script:peakPrivateBytes, $peak)
    $stdout = $process.StandardOutput.ReadToEnd().Trim()
    $stderr = $process.StandardError.ReadToEnd().Trim()
    $payload = $stdout | ConvertFrom-Json
    $after = Get-RequestCount $Role $CountPath
    $actualRequests = $after - $before
    $codePass = if ($Mode -eq "R2SupplierRetry") { $process.ExitCode -eq 0 -and $payload.error_code -eq $ExpectedCode } elseif ($ExpectedCode -eq "PASS") { $process.ExitCode -eq 0 -and $payload.status -eq "PASS" -and $payload.prototype_body_match } else { $process.ExitCode -eq 2 -and $payload.error_code -eq $ExpectedCode }
    $countPass = $ExpectedRequests -lt 0 -or $actualRequests -eq $ExpectedRequests
    $counterPass = if ($ExpectedCode -eq "CERTIFICATE_VALIDATION") { [int]$payload.requests -eq 1 -and [int]$payload.retries -eq 0 } else { $ExpectedRequests -lt 0 -or [int]$payload.requests -eq $actualRequests }
    $script:results += [ordered]@{
        name = $Name
        expected = $ExpectedCode
        observed = if ($ExpectedCode -eq "PASS") { $payload.status } else { $payload.error_code }
        process_exit_code = $process.ExitCode
        http_status = $payload.http_status
        elapsed_ms = $payload.elapsed_ms
        private_bytes_peak_sampled = $peak
        server_requests = $actualRequests
        transport_requests = $payload.requests
        retries = $payload.retries
        redirects = $payload.redirects
        stderr = $stderr
        pass = $codePass -and $countPass -and $counterPass
    }
}

function Start-CertificateStoreChange {
    param([string]$Action, [string]$CertificatePath, [string]$StdOut, [string]$StdErr)
    $escapedPath = $CertificatePath.Replace("'", "''")
    $command = "`$ca = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new('$escapedPath'); `$store = [System.Security.Cryptography.X509Certificates.X509Store]::new('Root', 'CurrentUser'); `$store.Open('ReadWrite'); if ('$Action' -eq 'Add') { `$store.Add(`$ca) } else { `$store.Remove(`$ca) }; `$store.Close()"
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($command))
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = "powershell.exe"
    $info.Arguments = "-NoProfile -EncodedCommand $encoded"
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $info
    $process.Start() | Out-Null
    return $process
}

try {
    $serverScript = Join-Path $PSScriptRoot "https_test_server.py"
    $server = Start-Process -FilePath "python" -ArgumentList @("`"$serverScript`"", "`"$controlDir`"", "`"$certDir`"") -RedirectStandardOutput $serverOut -RedirectStandardError $serverErr -PassThru
    $portsPath = Join-Path $controlDir "ports.json"
    for ($attempt = 0; $attempt -lt 200 -and -not (Test-Path $portsPath); $attempt++) {
        if ($server.HasExited) { throw "HTTPS test server exited: $(Get-Content $serverErr -Raw)" }
        Start-Sleep -Milliseconds 50
    }
    if (-not (Test-Path $portsPath)) { throw "HTTPS test server did not publish its ports" }
    $ports = Get-Content $portsPath -Raw | ConvertFrom-Json
    $base = "https://localhost:$($ports.valid)"

    $trustedCertificate = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new((Join-Path $certDir "ca.pem"))
    $trustOut = Join-Path $controlDir "trust.txt"
    $trustErr = Join-Path $controlDir "trust-error.txt"
    $caPath = Join-Path $certDir "ca.pem"
    $trustProcess = Start-CertificateStoreChange -Action "Add" -CertificatePath $caPath -StdOut $trustOut -StdErr $trustErr
    for ($attempt = 0; $attempt -lt 200; $attempt++) {
        $trustProcess.Refresh()
        if ($trustProcess.HasExited -or $trustProcess.MainWindowHandle -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 50
    }
    if (-not $trustProcess.HasExited -and $trustProcess.MainWindowHandle -ne [IntPtr]::Zero) {
        try {
            & (Join-Path $PSScriptRoot "confirm-test-certificate.ps1") -ProcessId $trustProcess.Id -ExpectedThumbprint $trustedCertificate.Thumbprint
        }
        catch {
            $trustProcess.Refresh()
            if (-not $trustProcess.HasExited) { throw }
        }
    }
    if (-not $trustProcess.WaitForExit(10000)) { $trustProcess.Kill(); throw "The test certificate confirmation did not finish" }
    $trustProcess.StandardOutput.ReadToEnd() | Set-Content -Path $trustOut -Encoding utf8
    $trustProcess.StandardError.ReadToEnd() | Set-Content -Path $trustErr -Encoding utf8
    if ($trustProcess.ExitCode -ne 0) { throw "Temporary test root add failed: $(Get-Content $trustErr -Raw)" }
    $trustStore = [System.Security.Cryptography.X509Certificates.X509Store]::new("Root", "CurrentUser")
    $trustStore.Open("ReadOnly")
    $trustAdded = @($trustStore.Certificates | Where-Object Thumbprint -eq $trustedCertificate.Thumbprint).Count -eq 1
    $trustStore.Close()
    if (-not $trustAdded) { throw "certutil failed to add the temporary test root (exit $($trustProcess.ExitCode)): $(Get-Content $trustOut -Raw) $(Get-Content $trustErr -Raw)" }

    Invoke-Case "valid HTTPS and hostname" "$base/ok" 5000 $true "PASS" 1
    Invoke-Case "plain HTTP rejected before network" "http://localhost:$($ports.valid)/ok" 5000 $true "HTTPS_REQUIRED" 0
    Invoke-Case "URL credentials rejected" "https://user:password@localhost:$($ports.valid)/ok" 5000 $true "URL_REJECTED" 0
    Invoke-Case "self-signed certificate" "https://localhost:$($ports.self_signed)/ok" 5000 $true "CERTIFICATE_VALIDATION" 0 "self_signed" "/ok"
    Invoke-Case "expired certificate" "https://localhost:$($ports.expired)/ok" 5000 $true "CERTIFICATE_VALIDATION" 0 "expired" "/ok"
    Invoke-Case "wrong-host certificate" "https://localhost:$($ports.wrong_host)/ok" 5000 $true "CERTIFICATE_VALIDATION" 0 "wrong_host" "/ok"
    $okBeforeCross = Get-RequestCount "valid" "/ok"
    Invoke-Case "three same-host redirects" "$base/redirect/ok/0" 5000 $true "PASS" 4 "valid" "/redirect/ok/*"
    Invoke-Case "cross-host redirect" "$base/redirect/cross" 5000 $true "REDIRECT_CROSS_HOST" 1
    $crossPass = (Get-RequestCount "valid" "/ok") -eq $okBeforeCross
    Invoke-Case "HTTPS to HTTP redirect" "$base/redirect/downgrade" 5000 $true "REDIRECT_REJECTED" 1
    Invoke-Case "more than three redirects" "$base/redirect/many/0" 5000 $true "REDIRECT_LIMIT" 4 "valid" "/redirect/many/*"
    Invoke-Case "Retry-After delay seconds" "$base/retry/seconds" 5000 $true "PASS" 3
    Invoke-Case "Retry-After HTTP date" "$base/retry/http-date" 5000 $true "PASS" 2
    Invoke-Case "Retry-After beyond deadline" "$base/retry/beyond-deadline" 5000 $true "DEADLINE_EXCEEDED" 1
    Invoke-Case "temporary 503 retry" "$base/retry/503" 5000 $true "PASS" 3
    Invoke-Case "non-transient 500 not retried" "$base/retry/500" 5000 $true "HTTP_STATUS" 1
    Invoke-Case "receive deadline" "$base/slow" 5000 $true "DEADLINE_EXCEEDED" 1
    ($script:results | Where-Object name -eq "Retry-After beyond deadline").pass = ($script:results | Where-Object name -eq "Retry-After beyond deadline").pass -and ($script:results | Where-Object name -eq "Retry-After beyond deadline").elapsed_ms -lt 6000
    ($script:results | Where-Object name -eq "receive deadline").pass = ($script:results | Where-Object name -eq "receive deadline").pass -and ($script:results | Where-Object name -eq "receive deadline").elapsed_ms -ge 4500 -and ($script:results | Where-Object name -eq "receive deadline").elapsed_ms -lt 6000
    Invoke-Case "response body limit" "$base/large" 15000 $true "RESPONSE_LIMIT" 1
    if ($IncludeR2) {
        Invoke-Case "R2 GET body and Content-Type" "$base/ok" 5000 $false "PASS" 1 "valid" "/ok" "R2Get"
        Invoke-Case "R2 read-only POST body and Content-Type" "$base/ok" 5000 $false "PASS" 1 "valid" "/ok" "R2Post"
        Invoke-Case "R2 Content-Type rejected" "$base/html" 5000 $false "RESPONSE_CONTENT_TYPE" 1 "valid" "/html" "R2Get"
        Invoke-Case "R2 access is not empty success" "$base/access-denied" 5000 $false "ACCESS_DENIED" 1 "valid" "/access-denied" "R2Get"
        Invoke-Case "R2 three attempts maximum" "$base/retry/exhausted" 5000 $false "RETRY_EXHAUSTED" 3 "valid" "/retry/exhausted" "R2Get"
        Invoke-Case "Autorus 503 not retried" "$base/retry/exhausted" 5000 $false "HTTP_STATUS" 1 "valid" "/retry/exhausted" "R2SupplierRetry"
        Invoke-Case "R2 WinHTTP cancellation" "$base/slow" 5000 $false "SEARCH_CANCELLED" -1 "valid" "/slow" "R2Cancel"
        ($script:results | Where-Object name -eq "R2 WinHTTP cancellation").pass = ($script:results | Where-Object name -eq "R2 WinHTTP cancellation").pass -and ($script:results | Where-Object name -eq "R2 WinHTTP cancellation").elapsed_ms -lt 1500 -and ($script:results | Where-Object name -eq "R2 WinHTTP cancellation").server_requests -le 1
        Invoke-Case "R2 Retry-After cancellation" "$base/retry/cancel" 5000 $false "SEARCH_CANCELLED" -1 "valid" "/retry/cancel" "R2RetryCancel"
        ($script:results | Where-Object name -eq "R2 Retry-After cancellation").pass = ($script:results | Where-Object name -eq "R2 Retry-After cancellation").pass -and ($script:results | Where-Object name -eq "R2 Retry-After cancellation").elapsed_ms -lt 7000 -and ($script:results | Where-Object name -eq "R2 Retry-After cancellation").server_requests -le 1 -and ($script:results | Where-Object name -eq "R2 Retry-After cancellation").http_status -eq 429
    }
    $lastCross = $script:results | Where-Object name -eq "cross-host redirect"
    $lastCross.pass = $lastCross.pass -and $crossPass
}
finally {
    if (Test-Path (Join-Path $controlDir "stop")) { throw "Unexpected pre-existing stop file" }
    "stop" | Set-Content -Path (Join-Path $controlDir "stop") -Encoding ASCII
    if ($null -ne $server) {
        $server.WaitForExit(10000) | Out-Null
        if (-not $server.HasExited) { $server.Kill() }
    }
    if ($trustAdded -and $null -ne $trustedCertificate) {
        $removeOut = Join-Path $controlDir "trust-removal.txt"
        $removeErr = Join-Path $controlDir "trust-removal-error.txt"
        $removeProcess = Start-CertificateStoreChange -Action "Remove" -CertificatePath $caPath -StdOut $removeOut -StdErr $removeErr
        for ($attempt = 0; $attempt -lt 200; $attempt++) {
            $removeProcess.Refresh()
            if ($removeProcess.HasExited -or $removeProcess.MainWindowHandle -ne [IntPtr]::Zero) { break }
            Start-Sleep -Milliseconds 50
        }
        if (-not $removeProcess.HasExited -and $removeProcess.MainWindowHandle -ne [IntPtr]::Zero) {
            try {
                & (Join-Path $PSScriptRoot "confirm-test-certificate.ps1") -ProcessId $removeProcess.Id -ExpectedThumbprint $trustedCertificate.Thumbprint
            }
            catch {
                $removeProcess.Refresh()
                if (-not $removeProcess.HasExited) { throw }
            }
        }
        if (-not $removeProcess.WaitForExit(10000)) { $removeProcess.Kill(); throw "The test certificate removal did not finish" }
        $removeProcess.StandardOutput.ReadToEnd() | Set-Content -Path $removeOut -Encoding utf8
        $removeProcess.StandardError.ReadToEnd() | Set-Content -Path $removeErr -Encoding utf8
        if ($removeProcess.ExitCode -ne 0) { throw "Temporary test root removal failed: $(Get-Content $removeErr -Raw)" }
        $removeStore = [System.Security.Cryptography.X509Certificates.X509Store]::new("Root", "CurrentUser")
        $removeStore.Open("ReadOnly")
        $trustRemoved = @($removeStore.Certificates | Where-Object Thumbprint -eq $trustedCertificate.Thumbprint).Count -eq 0
        $removeStore.Close()
        if (-not $trustRemoved) { throw "certutil failed to remove the temporary test root (exit $($removeProcess.ExitCode)): $(Get-Content $removeOut -Raw) $(Get-Content $removeErr -Raw)" }
    }
    if ($null -ne $trustedCertificate) { $trustedCertificate.Dispose() }
    Get-ChildItem $certDir -Filter "*.key" -File | Remove-Item -Force
}

$source = [IO.File]::ReadAllText((Join-Path $root "src\http.rs"))
$noIgnoreFlags = -not $source.Contains("SECURITY_FLAG_IGNORE")
$requests = Get-Requests
$report = [ordered]@{
    task = if ($IncludeR2) { "R2-T02" } else { "R0-T04" }
    status = if (@($script:results | Where-Object { -not $_.pass }).Count -eq 0 -and $trustRemoved -and $noIgnoreFlags -and $script:peakPrivateBytes -le 96MB) { "PASS" } else { "FAIL" }
    server = "Python test-only loopback HTTPS; no supplier endpoint"
    certificate_trust_scope = "CurrentUser temporary test CA"
    certificate_trust_added = $trustAdded
    certificate_trust_removed = $trustRemoved
    private_keys_removed = @(Get-ChildItem $certDir -Filter "*.key" -File).Count -eq 0
    no_certificate_ignore_flags = $noIgnoreFlags
    private_bytes_peak_sampled = $script:peakPrivateBytes
    private_bytes_limit = 96MB
    exe_sha256 = (Get-FileHash -Algorithm SHA256 $exe).Hash
    cases = $script:results
    server_requests = $requests
    server_stderr = if (Test-Path $serverErr) { Get-Content $serverErr -Raw } else { "" }
}
$reportPath = Join-Path $artifactDir "network-report.json"
$report | ConvertTo-Json -Depth 10 | Set-Content -Path $reportPath -Encoding UTF8
if ($report.status -ne "PASS") {
    $failures = $script:results | Where-Object { -not $_.pass } | ForEach-Object { $_.name }
    throw "Network checks failed: $($failures -join ', '). Report: $reportPath"
}
Write-Output "R0-T04 TLS/redirect/deadline/retry checks: PASS"
Write-Output "Sampled private bytes peak: $script:peakPrivateBytes"
Write-Output "Report: $reportPath"
