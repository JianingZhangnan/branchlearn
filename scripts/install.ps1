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
    Invoke-WebRequest "$releaseUrl/$asset" -OutFile $archive
    $checksums = (Invoke-WebRequest "$releaseUrl/SHA256SUMS").Content
    $expected = (($checksums -split "`n") | Where-Object { $_ -match ('\s+\*?' + [regex]::Escape($asset) + '\s*$') }) -split '\s+' | Select-Object -First 1
    if (-not $expected -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ine $expected) { throw 'Release checksum mismatch' }
    Expand-Archive -LiteralPath $archive -DestinationPath (Join-Path $staging 'payload')
    $executable = Join-Path $staging 'payload/branchlearn.exe'
    if (-not (Test-Path -LiteralPath $executable)) { throw 'Release binary is missing' }
    New-Item -ItemType Directory -Path $bin -Force | Out-Null
    Copy-Item -LiteralPath $executable -Destination (Join-Path $bin 'branchlearn.exe') -Force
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
