# SPDX-License-Identifier: GPL-3.0-or-later
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
if (-not $IsWindows -or $env:RUNNER_ARCH -ne 'X64' -or $env:GITHUB_ACTIONS -ne 'true') {
    throw 'Run this packager on the GitHub Actions Windows x64 runner.'
}
$commit = git rev-parse HEAD
if ($LASTEXITCODE -ne 0 -or $commit -ne $env:GITHUB_SHA) { throw 'Unexpected checkout' }
$tracked = git status --porcelain --untracked-files=all
if ($LASTEXITCODE -ne 0 -or $tracked) { throw 'Expected a clean tracked checkout' }
$bindings = @{}
foreach ($line in Get-Content -LiteralPath 'packaging/windows/notice-inputs.txt') {
    if ($line -notmatch '^([a-f0-9]{40}) ([A-Za-z0-9_./-]+)$') { throw 'Malformed Windows notice input' }
    $hash, $path = $Matches[1], $Matches[2]
    if ($bindings.ContainsKey($path)) { throw "Duplicate Windows notice input: $path" }
    $bindings[$path] = $hash
}
$manifests = @(git ls-files -- Cargo.toml ':(glob)**/Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate Cargo manifests' }
$noticeFiles = @(git ls-files -- packaging/windows scripts/generate-windows-notices | Where-Object { $_ -ne 'packaging/windows/notice-inputs.txt' })
if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate notice inputs' }
$noticeInputs = $manifests + $noticeFiles + @('Cargo.lock', 'THIRD-PARTY-NOTICES.txt')
if ($bindings.Count -ne $noticeInputs.Count) { throw 'Windows notice input set is stale' }
foreach ($path in $noticeInputs) {
    $blob = git rev-parse "HEAD:$path"
    if ($LASTEXITCODE -ne 0 -or $blob -cne $bindings[$path]) { throw "Regenerate Windows notices and bindings: $path" }
}
$lock = (Get-Content -LiteralPath 'Cargo.lock' -Raw).Replace([string][char]13 + [char]10, [string][char]10)
$lockSha = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($lock))).ToLowerInvariant()
if ("Cargo.lock SHA-256:     $lockSha" -cnotin (Get-Content -LiteralPath 'THIRD-PARTY-NOTICES.txt')) {
    throw 'Windows notices do not correspond to this Cargo.lock'
}
$output = 'artifacts/windows-portable'
if (Test-Path -LiteralPath $output) { throw 'Package output already exists' }
New-Item -ItemType Directory -Path "$output/download", "$output/stage" | Out-Null
$target = 'x86_64-pc-windows-msvc'
if ((Test-Path Env:RUSTFLAGS) -or (Test-Path Env:CARGO_ENCODED_RUSTFLAGS) -or (Test-Path Env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS)) {
    throw 'Ambient Rust flags may override the portable build configuration'
}
$projectZip = "$output/project.zip"
git -c core.autocrlf=false -c core.eol=lf archive --format=zip --prefix=rwildfire/ --output="$projectZip" $commit
if ($LASTEXITCODE -ne 0) { throw 'Source snapshot creation failed' }
Expand-Archive -LiteralPath $projectZip -DestinationPath "$output/source-check"
foreach ($path in $noticeInputs + @('LICENSE', 'LICENSE-LGPL-2.1', 'scripts/package-windows-portable.ps1', 'scripts/stage-windows-registry.py', 'docs/windows-notices.md')) {
    $expectedBlob = git rev-parse "HEAD:$path"
    if ($LASTEXITCODE -ne 0) { throw "Could not identify source input: $path" }
    $archivedBlob = git hash-object --no-filters "$output/source-check/rwildfire/$path"
    if ($LASTEXITCODE -ne 0 -or $archivedBlob -cne $expectedBlob) { throw "Source snapshot differs from Git: $path" }
}
Write-Host 'Project source snapshot verified against committed inputs'
$sourceZip = 'rwildfire-source.tar.gz'
$sourceDir = (Resolve-Path "$output/source-check").Path
$sourceArchive = Join-Path (Resolve-Path "$output/download").Path $sourceZip
$seedHome = (New-Item -ItemType Directory -Path "$output/seed-cargo-home").FullName
$seedBuild = (New-Item -ItemType Directory -Path "$output/seed-build").FullName
$sourceRoot = Join-Path $sourceDir 'rwildfire'
$previousCargoHome = $env:CARGO_HOME
$registryProtocol = $env:CARGO_REGISTRIES_CRATES_IO_PROTOCOL
$crt = 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=-crt-static"]'
Push-Location $sourceRoot
try {
    $env:CARGO_HOME = $seedHome
    $env:CARGO_REGISTRIES_CRATES_IO_PROTOCOL = 'sparse'
    cargo --config $crt build --locked --release -p rwildfire-desktop --target $target --target-dir $seedBuild
    if ($LASTEXITCODE -ne 0) { throw 'Target-scoped desktop seed build failed' }
    cargo --config $crt build --locked --release -p rwildfire-cpu --bin rwildfire --target $target --target-dir $seedBuild
    if ($LASTEXITCODE -ne 0) { throw 'Target-scoped CLI seed build failed' }
    python scripts/stage-windows-registry.py $sourceRoot $seedHome
    if ($LASTEXITCODE -ne 0) { throw 'Could not stage locked dependency sources' }
    New-Item -ItemType Directory -Force -Path .cargo | Out-Null
    @'
paths = ["overrides/libloading-0.8.9"]
[source.crates-io]
replace-with = "packaged-source"
[source.packaged-source]
local-registry = "registry"
'@ | Set-Content -Encoding utf8 .cargo/config.toml
} finally {
    Pop-Location
    $env:CARGO_HOME = $previousCargoHome
    $env:CARGO_REGISTRIES_CRATES_IO_PROTOCOL = $registryProtocol
}
Write-Host 'Source dependency inventory:'
Get-Content -LiteralPath "$sourceRoot/source-registry.json"
$versionPin = '1.100.1'
$rustRevision = '20ddd01716a87c0fcf06ae4752d85a4abc15bcdf'
$rustSrcSha = '7fa2b6310c255785f6567c5745b38a7c75070703f777d0c8c53a867019b31128'
$rustSrc = "$sourceDir/rwildfire/rust-src-$versionPin.tar.xz"
Invoke-WebRequest -Uri "https://static.rust-lang.org/dist/rust-src-$versionPin.tar.xz" -OutFile $rustSrc
if ((Get-FileHash -LiteralPath $rustSrc -Algorithm SHA256).Hash -ine $rustSrcSha) { throw 'Rust source checksum mismatch' }
$rustExtract = (New-Item -ItemType Directory -Path "$output/rust-src").FullName
tar.exe -xf $rustSrc -C $rustExtract
if ($LASTEXITCODE -ne 0 -or (Get-Content -LiteralPath "$rustExtract/rust-src-$versionPin/git-commit-hash" -Raw).Trim() -cne $rustRevision) {
    throw 'Rust source identity mismatch'
}
tar.exe -czf $sourceArchive -C $sourceDir rwildfire
if ($LASTEXITCODE -ne 0) { throw 'Could not archive packaged sources' }
$rebuild = (New-Item -ItemType Directory -Path "$output/rebuild").FullName
tar.exe -xzf $sourceArchive -C $rebuild
if ($LASTEXITCODE -ne 0) { throw 'Could not extract packaged sources' }
if ((Test-Path -LiteralPath "$rebuild/rwildfire/registry/libloading-0.8.9.crate") -or
    (Get-ChildItem -LiteralPath "$rebuild/rwildfire/overrides/libloading-0.8.9" -File -Recurse -Filter '*.dll')) {
    throw 'Unexpected libloading archive or DLL in extracted source'
}
$build = (New-Item -ItemType Directory -Path "$output/build").FullName
$cargoHome = (New-Item -ItemType Directory -Path "$output/empty-cargo-home").FullName
$previousCargoHome = $env:CARGO_HOME
Push-Location (Join-Path $rebuild 'rwildfire')
try {
    $env:CARGO_HOME = $cargoHome
    cargo --config $crt build --offline --locked --release -p rwildfire-desktop --target $target --target-dir $build
    if ($LASTEXITCODE -ne 0) { throw 'Offline desktop release build from the source archive failed' }
    cargo --config $crt build --offline --locked --release -p rwildfire-cpu --bin rwildfire --target $target --target-dir $build
    if ($LASTEXITCODE -ne 0) { throw 'Offline CLI release build from the source archive failed' }
} finally {
    Pop-Location
    $env:CARGO_HOME = $previousCargoHome
}
Write-Host 'Built release desktop and CLI executables offline from the extracted source archive and empty Cargo home'
$exe = 'rwildfire-desktop.exe'
$cliExe = 'rwildfire.exe'
Copy-Item -LiteralPath "$build/$target/release/$exe" -Destination "$output/stage/$exe"
Copy-Item -LiteralPath "$build/$target/release/$cliExe" -Destination "$output/stage/$cliExe"
$documents = @('README.md', 'LICENSE', 'LICENSE-APACHE-2.0', 'LICENSE-FASTNOISE', 'LICENSE-LGPL-2.1', 'NOTICE.md', 'THIRD-PARTY-NOTICES.txt', 'SOURCE.txt')
foreach ($file in $documents | Where-Object { $_ -ne 'SOURCE.txt' }) {
    Copy-Item -LiteralPath "$rebuild/rwildfire/$file" -Destination "$output/stage/$file"
}
$sourceHash = (Get-FileHash -LiteralPath "$output/download/$sourceZip" -Algorithm SHA256).Hash.ToLowerInvariant()
$rustc = @(rustc -Vv)
if ($LASTEXITCODE -ne 0 -or "commit-hash: $rustRevision" -cnotin $rustc -or "release: $versionPin" -cnotin $rustc) { throw 'Unexpected Rust compiler identity' }
$sysroot = rustc --print sysroot
if ($LASTEXITCODE -ne 0) { throw 'Could not identify Rust sysroot' }
$rustDocs = Join-Path $sysroot 'share/doc/rust'
$noticeDir = (New-Item -ItemType Directory -Path "$output/stage/rust-licenses").FullName
Copy-Item -LiteralPath "$rustDocs/COPYRIGHT-library.html" -Destination $noticeDir
$licenseTexts = @(Get-ChildItem -LiteralPath "$rustDocs/licenses" -File -Filter '*.txt')
if ($licenseTexts.Count -eq 0) { throw 'Rust distribution license texts are missing' }
foreach ($file in $licenseTexts) { Copy-Item -LiteralPath $file.FullName -Destination $noticeDir }
Copy-Item -LiteralPath "$rustExtract/rust-src-$versionPin/rust-src/lib/rustlib/src/rust/library/compiler-builtins/LICENSE.txt" -Destination "$noticeDir/compiler-builtins-LICENSE.txt"
@"
Source commit: $commit
Project source: $env:GITHUB_SERVER_URL/$env:GITHUB_REPOSITORY/tree/$commit
Corresponding source archive produced with this ZIP: $sourceZip
Source archive SHA-256: $sourceHash
The source archive includes Cargo.lock, target-scoped registry inputs and matching Rust library sources ($rustSrcSha).
It uses a libloading 0.8.9 source override that omits two unused prebuilt test DLLs.
See source-registry.json in the source companion for its inventory and omission hashes.
This unsigned build requires the current Microsoft Visual C++ x64 Redistributable:
https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist
No Microsoft runtime is bundled. This is an unsigned tester build, not a release.
This note does not authorize distribution; see the paired provenance record.
See docs/windows-notices.md in that source archive for the locked rebuild.

Compiler:
$($rustc -join [Environment]::NewLine)
"@ | Set-Content -Encoding utf8 "$output/stage/SOURCE.txt"
$zip = "$output/download/rwildfire-desktop-windows-x64.zip"
[System.IO.Compression.ZipFile]::CreateFromDirectory((Resolve-Path "$output/stage").Path, (Join-Path (Get-Location).Path $zip))
$archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $zip).Path)
try {
    $noticeEntries = @(Get-ChildItem -LiteralPath $noticeDir -File | ForEach-Object { "rust-licenses/$($_.Name)" })
    $expected = (($documents + $exe + $cliExe + $noticeEntries) | Sort-Object) -join ','
    $actual = ($archive.Entries | Where-Object Name | ForEach-Object FullName | Sort-Object) -join ','
    if ($actual -cne $expected) { throw 'Unexpected ZIP contents' }
} finally { $archive.Dispose() }
Expand-Archive -LiteralPath $zip -DestinationPath "$output/extracted"
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
$candidates = @(& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC/Tools/MSVC/**/bin/Hostx64/x64/dumpbin.exe')
if ($LASTEXITCODE -ne 0 -or $candidates.Count -eq 0) { throw 'MSVC dumpbin was not located' }
$dumpbin = $candidates[0]
$report = & $dumpbin /nologo /headers /dependents "$output/extracted/$exe"
if ($LASTEXITCODE -ne 0 -or -not ($report -match '^\s*8664 machine \(x64\)')) { throw 'Expected an x64 PE executable (desktop)' }
$imports = @($report | ForEach-Object { if ($_ -match '^\s*([A-Za-z0-9_.-]+[.]dll)\s*$') { $Matches[1] } } | Sort-Object -Unique)
if ('KERNEL32.dll' -notin $imports) { throw 'Expected Windows import list was not found (desktop)' }
if ('VCRUNTIME140.dll' -notin $imports) { throw 'Expected separately installed Visual C++ runtime import (desktop)' }
Write-Host "Packaged x64 PE imports (desktop): $($imports -join ', ')"
$cliReport = & $dumpbin /nologo /headers /dependents "$output/extracted/$cliExe"
if ($LASTEXITCODE -ne 0 -or -not ($cliReport -match '^\s*8664 machine \(x64\)')) { throw 'Expected an x64 PE executable (CLI)' }
$cliImports = @($cliReport | ForEach-Object { if ($_ -match '^\s*([A-Za-z0-9_.-]+[.]dll)\s*$') { $Matches[1] } } | Sort-Object -Unique)
if ('KERNEL32.dll' -notin $cliImports) { throw 'Expected Windows import list was not found (CLI)' }
if ('VCRUNTIME140.dll' -notin $cliImports) { throw 'Expected separately installed Visual C++ runtime import (CLI)' }
Write-Host "Packaged x64 PE imports (CLI): $($cliImports -join ', ')"
$versionLines = @(& "$output/extracted/$exe" --version)
if ($LASTEXITCODE -ne 0 -or $versionLines.Count -ne 1 -or $versionLines[0] -notmatch '^rwildfire-desktop [0-9]+[.][0-9]+[.][0-9]+$') { throw 'Packaged desktop executable version smoke failed' }
$version = [string]$versionLines[0]
Write-Host "Extracted Windows desktop executable: $version"
$cliVersionLines = @(& "$output/extracted/$cliExe" --version)
if ($LASTEXITCODE -ne 0 -or $cliVersionLines.Count -ne 1 -or $cliVersionLines[0] -notmatch '^rwildfire [0-9]+[.][0-9]+[.][0-9]+$') { throw 'Packaged CLI executable version smoke failed' }
$cliVersion = [string]$cliVersionLines[0]
Write-Host "Extracted Windows CLI executable: $cliVersion"
$inspectLines = @(& "$output/extracted/$cliExe" inspect fixtures/translation-only.flame --json)
if ($LASTEXITCODE -ne 0 -or $inspectLines.Count -ne 1) { throw 'Packaged CLI inspect smoke failed' }
$inspectJson = [string]$inspectLines[0] | ConvertFrom-Json
if ($inspectJson.admitted -isnot [bool] -or -not $inspectJson.admitted -or $inspectJson.layout -cne 'flat') { throw "Unexpected packaged CLI inspect output: $($inspectLines[0])" }
$dryRunOut = "$output/cli-dry-run.png"
$dryRunLines = @(& "$output/extracted/$cliExe" render fixtures/translation-only.flame -o $dryRunOut --dry-run --json)
if ($LASTEXITCODE -ne 0 -or $dryRunLines.Count -ne 1) { throw 'Packaged CLI render --dry-run smoke failed' }
$dryRunJson = [string]$dryRunLines[0] | ConvertFrom-Json
if ($dryRunJson.ok -isnot [bool] -or -not $dryRunJson.ok -or $dryRunJson.dry_run -isnot [bool] -or -not $dryRunJson.dry_run -or (Test-Path -LiteralPath $dryRunOut)) {
    throw "Unexpected packaged CLI dry-run output or stray file: $($dryRunLines[0])"
}
Write-Host 'Packaged Windows CLI inspect and render --dry-run smoke checks passed'
$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
@("$hash  rwildfire-desktop-windows-x64.zip", "$sourceHash  $sourceZip") | Set-Content -Encoding ascii "$output/download/SHA256SUMS"
[ordered]@{
    commit = $commit
    source = "$env:GITHUB_SERVER_URL/$env:GITHUB_REPOSITORY/tree/$commit"
    run = "$env:GITHUB_SERVER_URL/$env:GITHUB_REPOSITORY/actions/runs/$env:GITHUB_RUN_ID"
    attempt = $env:GITHUB_RUN_ATTEMPT
    target = $target
    version = $version
    cli_version = $cliVersion
    pe_imports = $imports
    cli_pe_imports = $cliImports
    cargo_lock_lf_sha256 = $lockSha
    zip_sha256 = $hash
    interactive_windows_tested = $false
    source_archive_sha256 = $sourceHash
    rust_src_sha256 = $rustSrcSha
    rustc = $rustc
    distribution_reviewed = $false
    release_eligible = $false
} | ConvertTo-Json | Set-Content -Encoding utf8 "$output/download/provenance.json"
