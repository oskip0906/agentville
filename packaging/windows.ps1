param([string]$Target = $env:CARGO_BUILD_TARGET)

$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
$oldFlags = $env:RUSTFLAGS
$stage = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
try {
    if (!$Target) {
        $Target = ((rustc -vV | Select-String '^host: ') -replace '^host: ', '').Trim()
    }
    switch ($Target) {
        'x86_64-pc-windows-msvc' {
            $platform = 'windows-msvc'
            $env:RUSTFLAGS = "$oldFlags -C target-feature=+crt-static".Trim()
        }
        'x86_64-pc-windows-gnu' { $platform = 'windows-gnu' }
        default { throw 'Use the x86_64 Windows MSVC or GNU toolchain.' }
    }
    cargo build --locked --release --bin agentville --target-dir target --target $Target
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    New-Item -ItemType Directory -Force -Path dist | Out-Null
    New-Item -ItemType Directory -Path $stage | Out-Null
    $exe = Join-Path $stage 'AgentVille.exe'
    Copy-Item -LiteralPath "target/$Target/release/agentville.exe" -Destination $exe
    python packaging/vendor.py $platform $stage $stage
    if ($LASTEXITCODE -ne 0) { throw 'Dependency verification failed.' }
    $check = Start-Process -FilePath $exe -ArgumentList '--version' -PassThru -Wait
    if ($check.ExitCode -ne 0) { throw 'Packaged executable failed to start.' }
    $version = (Select-String -Path Cargo.toml -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
    $archive = "dist/AgentVille-$version-windows-x86_64.zip"
    Compress-Archive -Path "$stage/*" -DestinationPath $archive -Force
    Get-Item -LiteralPath $archive
    $compiler = Get-Command makensis.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($compiler) {
        $setup = Join-Path (Resolve-Path dist).Path "AgentVille-$version-windows-x86_64-setup.exe"
        & $compiler.Source "/DPAYLOAD=$stage" "/DOUTPUT=$setup" "/DVERSION=$version" packaging/windows.nsi
        if ($LASTEXITCODE -ne 0) { throw 'Windows installer build failed.' }
        Get-Item -LiteralPath $setup
    }
} finally {
    $env:RUSTFLAGS = $oldFlags
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    Pop-Location
}
