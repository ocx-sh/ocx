# Kind: LIB (dot-sourced). Windows PowerShell 5.1 and pwsh 7 syntax only: no ?. ?? ternary or &&.
# One-span-per-step emitter over OTLP/HTTP JSON with Invoke-RestMethod. Soft failure, bounded time (2 s).
# Reads the spec variables only: TRACEPARENT, OTEL_EXPORTER_OTLP_ENDPOINT, OTEL_EXPORTER_OTLP_TRACES_ENDPOINT,
#   OTEL_EXPORTER_OTLP_HEADERS, OTEL_EXPORTER_OTLP_TRACES_HEADERS, OTEL_SERVICE_NAME,
#   OTEL_RESOURCE_ATTRIBUTES, OTEL_SDK_DISABLED, OTEL_TRACES_EXPORTER.
# Reads its own switch: TELSPAN_IGNORE_ENV=1 starts a fresh root and ignores the inherited TRACEPARENT.
# Off: OTEL_SDK_DISABLED equal to true in any letter case, or OTEL_TRACES_EXPORTER equal to none.
# String comparison uses -eq (case-insensitive) for the switches and -cmatch for the id grammar.

function New-OtelId {
    param([Parameter(Mandatory)][int]$Bytes)
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $buf = New-Object byte[] $Bytes
        for ($i = 0; $i -lt 5; $i++) {
            $rng.GetBytes($buf)
            $hex = [BitConverter]::ToString($buf).Replace('-', '').ToLowerInvariant()
            if ($hex -cmatch '[1-9a-f]') { return $hex }
        }
    } finally { $rng.Dispose() }
    return ''
}

function Get-OtelNowNs {
    [string](([DateTime]::UtcNow.Ticks - 621355968000000000) * 100)
}

# The kill switch and the exporter selection. -eq compares without regard to case: TRUE, True and true all match.
function Test-OtelOff {
    if ($env:OTEL_SDK_DISABLED -eq 'true') { return $true }
    if ($env:OTEL_TRACES_EXPORTER -eq 'none') { return $true }
    return $false
}

# -cmatch, never -match: -match is case-insensitive and would accept an uppercase traceparent.
function Read-OtelTraceparent {
    param([string]$Value)
    if ($Value -cmatch '^00-([0-9a-f]{32})-([0-9a-f]{16})-([0-9a-f]{2})$') {
        $t = $Matches[1]; $s = $Matches[2]; $f = $Matches[3]
        if ($t -cmatch '[1-9a-f]' -and $s -cmatch '[1-9a-f]') {
            return @{ Trace = $t; Span = $s; Flags = $f }
        }
    }
    return $null
}

function ConvertTo-OtelAttributes {
    param([string[]]$Pairs)
    $out = @()
    foreach ($p in $Pairs) {
        $i = $p.IndexOf('=')
        if ($i -lt 1) { continue }
        $out += @{ key = $p.Substring(0, $i); value = @{ stringValue = $p.Substring($i + 1) } }
    }
    , $out
}

function Send-OtelSpan {
    param([Parameter(Mandatory)][hashtable]$Span)
    if (Test-OtelOff) { return }
    $ep = $env:OTEL_EXPORTER_OTLP_TRACES_ENDPOINT
    if (-not $ep) {
        if (-not $env:OTEL_EXPORTER_OTLP_ENDPOINT) { return }
        $ep = $env:OTEL_EXPORTER_OTLP_ENDPOINT.TrimEnd('/') + '/v1/traces'
    }
    try {
        $svc = if ($env:OTEL_SERVICE_NAME) { $env:OTEL_SERVICE_NAME } else { 'unknown_service' }
        $res = @("service.name=$svc")
        if ($env:OTEL_RESOURCE_ATTRIBUTES) { $res += $env:OTEL_RESOURCE_ATTRIBUTES.Split(',') }
        $s = @{
            traceId = $Span.Trace; spanId = $Span.Span; name = $Span.Name; kind = 1
            startTimeUnixNano = $Span.StartNs; endTimeUnixNano = $Span.EndNs
            attributes = (ConvertTo-OtelAttributes $Span.Attributes); status = @{ code = $Span.Status }
        }
        if ($Span.Parent) { $s.parentSpanId = $Span.Parent }
        $body = @{ resourceSpans = @(@{
                    resource = @{ attributes = (ConvertTo-OtelAttributes $res) }
                    scopeSpans = @(@{ scope = @{ name = 'telspan-shell' }; spans = @($s) })
                }) }
        $json = ConvertTo-Json -InputObject $body -Depth 12 -Compress
        # The credential stays in-process: Invoke-RestMethod sets the header, no argv, no log line.
        $headers = @{}
        $raw = if ($env:OTEL_EXPORTER_OTLP_TRACES_HEADERS) { $env:OTEL_EXPORTER_OTLP_TRACES_HEADERS } else { $env:OTEL_EXPORTER_OTLP_HEADERS }
        if ($raw) {
            foreach ($h in $raw.Split(',')) {
                $i = $h.IndexOf('=')
                if ($i -ge 1) { $headers[$h.Substring(0, $i)] = $h.Substring($i + 1) }
            }
        }
        # A byte[] body fixes the encoding to UTF-8 on every version. The timeout is a literal: 0 would wait forever.
        $null = Invoke-RestMethod -Uri $ep -Method Post -Headers $headers -ContentType 'application/json' `
            -Body ([System.Text.Encoding]::UTF8.GetBytes($json)) -TimeoutSec 2 -ErrorAction Stop
    } catch {
        [Console]::Error.WriteLine("otel: export failed ($($_.Exception.GetType().Name)), span dropped")
    }
}

# Start-OtelSpan: adopt TRACEPARENT as the parent (or start a trace) and export this span's id. Off: changes nothing.
function Start-OtelSpan {
    param([Parameter(Mandatory)][string]$Name)
    $had = Test-Path Env:TRACEPARENT
    $prior = if ($had) { $env:TRACEPARENT } else { $null }
    $sp = @{ Name = $Name; Trace = ''; Span = ''; Parent = ''; Flags = '03'
        StartNs = (Get-OtelNowNs); Had = $had; Prior = $prior; Attributes = @(); Status = 0 }
    if (Test-OtelOff) { return $sp }
    $in = if ($env:TELSPAN_IGNORE_ENV -eq '1') { $null } else { $prior }
    $p = Read-OtelTraceparent $in
    if ($p) { $trace = $p.Trace; $parent = $p.Span; $flags = $p.Flags }
    else { $trace = New-OtelId 16; $parent = ''; $flags = '03' }   # sampled + W3C Level 2 random-trace-id
    $span = New-OtelId 8
    if ($trace -and $span) {
        $sp.Trace = $trace; $sp.Span = $span; $sp.Parent = $parent; $sp.Flags = $flags
        $env:TRACEPARENT = "00-$trace-$span-$flags"
    }
    $sp
}

function Stop-OtelSpan {
    param([Parameter(Mandatory)][hashtable]$Span, [int]$Status = 0, [string[]]$Attributes = @())
    $Span.Status = $Status; $Span.Attributes = $Attributes; $Span.EndNs = (Get-OtelNowNs)
    if ($Span.Trace -and $Span.Span -and (([Convert]::ToInt32($Span.Flags, 16) -band 1) -eq 1)) { Send-OtelSpan -Span $Span }
    if ($Span.Had) { $env:TRACEPARENT = $Span.Prior } else { Remove-Item Env:TRACEPARENT -ErrorAction SilentlyContinue }
}

# Invoke-OtelStep: one span around a script block; the block's exception becomes status error and rethrows.
function Invoke-OtelStep {
    param([Parameter(Mandatory)][string]$Name, [Parameter(Mandatory)][scriptblock]$Script)
    $sp = Start-OtelSpan -Name $Name
    try { & $Script; Stop-OtelSpan -Span $sp -Status 1 }
    catch { Stop-OtelSpan -Span $sp -Status 2 -Attributes @("exception.type=$($_.Exception.GetType().Name)"); throw }
}

# Add-OtelGithubEnv: append a non-secret NAME=VALUE line to GITHUB_ENV as UTF-8 without a BOM, valid on 5.1 and 7.
function Add-OtelGithubEnv {
    param([Parameter(Mandatory)][string]$Name, [Parameter(Mandatory)][string]$Value)
    [IO.File]::AppendAllText($env:GITHUB_ENV, "$Name=$Value" + [Environment]::NewLine, (New-Object System.Text.UTF8Encoding $false))
}
