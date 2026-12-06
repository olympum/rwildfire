# SPDX-License-Identifier: GPL-3.0-or-later
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
if (-not $IsWindows -or $env:RUNNER_ARCH -ne 'X64' -or $env:GITHUB_ACTIONS -ne 'true') {
    throw 'Run this packager on the GitHub Actions Windows x64 runner.'
}
$commit = git rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $commit -ne $env:GITHUB_SHA) { throw 'Unexpected checkout' }
$tracked = git status --porcelain --untracked-files=no
if ($LASTEXITCODE -ne 0 -or $tracked) { throw 'Expected a clean tracked checkout' }
$output = 'artifacts/windows-portable'
if (Test-Path -LiteralPath $output) { throw 'Package output already exists' }
New-Item -ItemType Directory -Path "$output/download", "$output/stage" | Out-Null
$target = 'x86_64-pc-windows-msvc'
cargo build --locked --release -p rwildfire-desktop --target $target --target-dir "$output/build"
if ($LASTEXITCODE -ne 0) { throw 'Locked release build failed' }
$exe = 'rwildfire-desktop.exe'
Copy-Item -LiteralPath "$output/build/$target/release/$exe" -Destination "$output/stage/$exe"
$documents = @('README.md', 'LICENSE', 'LICENSE-APACHE-2.0', 'LICENSE-FASTNOISE', 'NOTICE.md')
foreach ($file in $documents) { Copy-Item -LiteralPath $file -Destination "$output/stage/$file" }
$zip = "$output/download/rwildfire-desktop-windows-x64.zip"
[System.IO.Compression.ZipFile]::CreateFromDirectory((Resolve-Path "$output/stage").Path, (Join-Path (Get-Location).Path $zip))
$archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $zip).Path)
try {
    $expected = (($documents + $exe) | Sort-Object) -join ','
    $actual = ($archive.Entries.FullName | Sort-Object) -join ','
    if ($actual -cne $expected) { throw 'Unexpected ZIP contents' }
} finally { $archive.Dispose() }
Expand-Archive -LiteralPath $zip -DestinationPath "$output/extracted"
$version = & "$output/extracted/$exe" --version
if ($LASTEXITCODE -ne 0 -or $version -notmatch '^rwildfire-desktop [0-9]+[.][0-9]+[.][0-9]+$') { throw 'Packaged executable version smoke failed' }
Write-Host "Extracted Windows executable: $version"
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  rwildfire-desktop-windows-x64.zip" | Set-Content -Encoding ascii "$output/download/SHA256SUMS"
[ordered]@{
    commit = $commit
    source = "$env:GITHUB_SERVER_URL/$env:GITHUB_REPOSITORY/tree/$commit"
    run = "$env:GITHUB_SERVER_URL/$env:GITHUB_REPOSITORY/actions/runs/$env:GITHUB_RUN_ID"
    attempt = $env:GITHUB_RUN_ATTEMPT
    target = $target
    version = $version
    cargo_lock_sha256 = (Get-FileHash -LiteralPath Cargo.lock -Algorithm SHA256).Hash.ToLowerInvariant()
    zip_sha256 = $hash
    interactive_windows_tested = $false
    distribution_reviewed = $false
    release_eligible = $false
} | ConvertTo-Json | Set-Content -Encoding utf8 "$output/download/provenance.json"
