$ErrorActionPreference = 'Stop'
$repository = 'JianingZhangnan/branchlearn'
$version = $env:BRANCHLEARN_VERSION
if (-not $version) {
    $version = (Invoke-RestMethod "https://api.github.com/repos/$repository/releases/latest").tag_name
}
if ($version -notmatch '^v[0-9][A-Za-z0-9._-]*$') { throw 'Invalid release version' }
$asset = 'branchlearn-x86_64-pc-windows-msvc.zip'
$releaseUrl = "https://github.com/$repository/releases/download/$version"
$installRoot = Join-Path $env:USERPROFILE '.branchlearn'
$bin = Join-Path $installRoot 'bin'
$staging = Join-Path ([IO.Path]::GetTempPath()) ('branchlearn-install-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $staging -Force | Out-Null
try {
    $archive = Join-Path $staging $asset
    Invoke-WebRequest "$releaseUrl/$asset" -OutFile $archive -UseBasicParsing
    $checksums = (Invoke-WebRequest "$releaseUrl/SHA256SUMS" -UseBasicParsing).Content
    if ($checksums -is [byte[]]) { $checksums = [Text.Encoding]::UTF8.GetString($checksums) }
    $expected = (($checksums -split "`n") | Where-Object { $_ -match ('\s+\*?' + [regex]::Escape($asset) + '\s*$') }) -split '\s+' | Select-Object -First 1
    if (-not $expected -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $expected) { throw 'Release checksum mismatch' }
    Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $staging 'payload')
    $executable = Join-Path $staging 'payload/branchlearn.exe'
    if (-not (Test-Path -LiteralPath $executable)) { throw 'Release binary is missing' }
    $nativeHelper = Join-Path $staging 'payload/branchlearn-native.exe'
    if (-not (Test-Path -LiteralPath $nativeHelper)) { throw 'Native navigation helper is missing' }
    New-Item -ItemType Directory -Path $bin -Force | Out-Null
    # The helper is independent of AGY/SDK and is only started on user navigation.
    # Replacing it while a navigation owns the layout must fail, not terminate it.
    $newHelper = Join-Path $bin ('.branchlearn-native-new-' + [guid]::NewGuid().ToString('N') + '.exe')
    try {
        Copy-Item -LiteralPath $nativeHelper -Destination $newHelper
        Move-Item -LiteralPath $newHelper -Destination (Join-Path $bin 'branchlearn-native.exe') -Force
    } finally {
        if (Test-Path -LiteralPath $newHelper) { Remove-Item -LiteralPath $newHelper -Force }
    }
    $newBinary = Join-Path $bin ('.branchlearn-new-' + [guid]::NewGuid().ToString('N') + '.exe')
    try {
        Copy-Item -LiteralPath $executable -Destination $newBinary
        for ($copyAttempt = 0; $copyAttempt -lt 20; $copyAttempt++) {
            try {
                Move-Item -LiteralPath $newBinary -Destination (Join-Path $bin 'branchlearn.exe') -Force
                break
            } catch {
                if ($copyAttempt -eq 19) { throw }
                Start-Sleep -Milliseconds 100
            }
        }
    } finally {
        if (Test-Path -LiteralPath $newBinary) { Remove-Item -LiteralPath $newBinary -Force }
    }
    $userPath = [string][Environment]::GetEnvironmentVariable('Path', 'User')
    if ($bin -notin ($userPath -split ';')) {
        [Environment]::SetEnvironmentVariable('Path', (($userPath.TrimEnd(';') + ';' + $bin).TrimStart(';')), 'User')
    }
    if ($bin -notin ($env:Path -split ';')) { $env:Path = "$bin;$env:Path" }
    & (Join-Path $bin 'branchlearn.exe') install
    if ($LASTEXITCODE -ne 0) { throw 'BranchLearn plugin installation failed' }
} finally {
    $resolvedStaging = [IO.Path]::GetFullPath($staging)
    $resolvedTemp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
    if ($resolvedStaging.StartsWith($resolvedTemp, [StringComparison]::OrdinalIgnoreCase) -and (Split-Path $resolvedStaging -Leaf) -like 'branchlearn-install-*') {
        Remove-Item -LiteralPath $resolvedStaging -Recurse -Force
    }
}
