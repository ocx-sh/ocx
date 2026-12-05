# Planted defects, for emitter_check.py --self-test only. Never copy this file.
# A case-sensitive kill switch (-ceq) and a case-insensitive id grammar (-match).
function Test-BadOff { if ($env:OTEL_SDK_DISABLED -ceq 'true') { return $true }; return $false }
function Test-BadId { param([string]$Id) $Id -match '^[0-9a-f]{32}$' }
