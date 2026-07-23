param(
    [string]$Uri = "http://127.0.0.1:18090/price-guard",
    [string]$ThreadId = "pyth-price-sentinel-demo",
    [string]$Content = "Call pyth_price_guard exactly once with feed_id e62df6c8b4a85fe1a67db44dc12de5db330f7ac66b72dc658afedf0f4a415b43, then report the live BTC/USD guard evidence. Do nothing financial.",
    [Security.SecureString]$SecureSecret
)

if ($null -eq $SecureSecret) {
    $SecureSecret = Read-Host "Webhook HMAC secret" -AsSecureString
}
$secretPointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($SecureSecret)
try {
    $secret = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($secretPointer)
} finally {
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($secretPointer)
}


$payload = [ordered]@{
    sender = "demo-operator"
    content = $Content
    thread_id = $ThreadId
}
$body = $payload | ConvertTo-Json -Compress
$encoding = [Text.Encoding]::UTF8
$hmac = New-Object Security.Cryptography.HMACSHA256
$hmac.Key = $encoding.GetBytes($secret)
try {
    $digest = $hmac.ComputeHash($encoding.GetBytes($body))
    $signature = ([BitConverter]::ToString($digest) -replace '-', '').ToLowerInvariant()
} finally {
    $hmac.Dispose()
    $secret = $null
}

Add-Type -AssemblyName System.Net.Http
$client = [Net.Http.HttpClient]::new()
try {
    $request = [Net.Http.HttpRequestMessage]::new([Net.Http.HttpMethod]::Post, $Uri)
    $request.Headers.Add("x-webhook-signature", "sha256=$signature")
    $request.Content = [Net.Http.StringContent]::new($body, $encoding, "application/json")
    $response = $client.SendAsync($request).GetAwaiter().GetResult()
    Write-Output "Webhook accepted: HTTP $([int]$response.StatusCode)"
    if (-not $response.IsSuccessStatusCode) {
        exit 1
    }
} finally {
    $client.Dispose()
}
