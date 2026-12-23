# Release maintainer tool. The private key stays in the Windows user key store.
[CmdletBinding(DefaultParameterSetName='Sign')]
param(
    [Parameter(Mandatory,ParameterSetName='Init')][switch]$Initialize,
    [Parameter(Mandatory,ParameterSetName='Sign')][string]$Executable,
    [Parameter(Mandatory,ParameterSetName='Sign')][string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
$name = 'SnapLingua.Update.v1'
$publicFile = Join-Path $PSScriptRoot 'src/update-public.blob'
$format = [Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob
if ($Initialize) {
    if ((Test-Path -LiteralPath $publicFile) -or [Security.Cryptography.CngKey]::Exists($name)) {
        throw 'The update identity already exists.'
    }
    $parameters = [Security.Cryptography.CngKeyCreationParameters]::new()
    $parameters.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowExport
    $key = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $name, $parameters)
    try { [IO.File]::WriteAllBytes($publicFile, $key.Export($format)) }
    finally { $key.Dispose() }
    return
}

$key = [Security.Cryptography.CngKey]::Open($name)
try {
    $expected = [IO.File]::ReadAllBytes($publicFile)
    if ([Convert]::ToBase64String($key.Export($format)) -cne [Convert]::ToBase64String($expected)) {
        throw 'This Windows user does not have the matching release key.'
    }
    $manifest = Get-Content (Join-Path $PSScriptRoot 'Cargo.toml') -Raw
    if ($manifest -notmatch '(?m)^version = "(\d+\.\d+\.\d+)"\s*$') { throw 'Expected a stable version.' }
    $version = $Matches[1]
    $binary = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Executable).Path)
    if ($binary.Length -lt 1024 -or $binary[0] -ne 77 -or $binary[1] -ne 90) { throw 'Invalid executable.' }
    $header = [Text.Encoding]::ASCII.GetBytes("SnapLingua windows-x64 v$version`n")
    [byte[]]$payload = $header + $binary
    $signer = [Security.Cryptography.ECDsaCng]::new($key)
    try {
        $signer.HashAlgorithm = [Security.Cryptography.CngAlgorithm]::Sha256
        $signature = $signer.SignData($payload)
        if ($signature.Length -ne 64 -or !$signer.VerifyData($payload, $signature)) { throw 'Signing failed.' }
    } finally { $signer.Dispose() }
    $file = Join-Path (Resolve-Path -LiteralPath $OutputDirectory).Path "SnapLingua-v$version-windows-x64.update"
    [IO.File]::WriteAllBytes($file, [byte[]]($signature + $payload))
    Write-Output $file
} finally { $key.Dispose() }
