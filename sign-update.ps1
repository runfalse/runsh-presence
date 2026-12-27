# Run once with -Initialize before the first build, then without it for each release.
[CmdletBinding()]
param(
    [switch]$Initialize,
    [string]$ReleaseDir = (Join-Path $PSScriptRoot 'target\release')
)
$ErrorActionPreference = 'Stop'
$keyName = 'RUNSH.PW Presence Release Signing v1'
$publicPath = Join-Path $PSScriptRoot 'assets\update-public.bin'
$format = [System.Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob
if ($Initialize) {
    if (Test-Path -LiteralPath $publicPath) { throw 'The verification key already exists.' }
    if (![System.Security.Cryptography.CngKey]::Exists($keyName)) {
        $parameters = [System.Security.Cryptography.CngKeyCreationParameters]::new()
        $parameters.ExportPolicy = [System.Security.Cryptography.CngExportPolicies]::AllowExport
        $parameters.KeyUsage = [System.Security.Cryptography.CngKeyUsages]::Signing
        $created = [System.Security.Cryptography.CngKey]::Create(
            [System.Security.Cryptography.CngAlgorithm]::ECDsaP256, $keyName, $parameters)
        $created.Dispose()
    }
}
$key = [System.Security.Cryptography.CngKey]::Open($keyName)
try {
    $public = $key.Export($format)
    if ($Initialize) {
        [IO.File]::WriteAllBytes($publicPath, $public)
        return
    }
    if ([Convert]::ToBase64String($public) -ne [Convert]::ToBase64String([IO.File]::ReadAllBytes($publicPath))) {
        throw 'The signing key does not match the application verification key.'
    }
    $binary = Get-Item -LiteralPath (Join-Path $ReleaseDir 'runsh-presence.exe')
    $info = $binary.VersionInfo
    $version = "$($info.FileMajorPart).$($info.FileMinorPart).$($info.FileBuildPart)"
    if ($version -eq '0.0.0') { throw 'Missing version resource.' }
    $prefix = [Text.Encoding]::ASCII.GetBytes("RUNSH.PW|win-x64|$version" + [char]10)
    $bytes = [IO.File]::ReadAllBytes($binary.FullName)
    $payload = [byte[]]::new($prefix.Length + $bytes.Length)
    $prefix.CopyTo($payload,0)
    $bytes.CopyTo($payload,$prefix.Length)
    $signer = [System.Security.Cryptography.ECDsaCng]::new($key)
    try {
        $signature = $signer.SignData($payload, [System.Security.Cryptography.HashAlgorithmName]::SHA256)
        [IO.File]::WriteAllBytes($binary.FullName + '.sig', $signature)
        Write-Output "Signed RUNSH.PW for Windows x64 v$version"
    } finally { $signer.Dispose() }
} finally { $key.Dispose() }
