$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    cargo build --locked --release --bin agentville --target-dir target
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    New-Item -ItemType Directory -Force -Path dist | Out-Null
    Copy-Item -LiteralPath target/release/agentville.exe -Destination dist/agentville.exe
    Get-Item -LiteralPath dist/agentville.exe
} finally {
    Pop-Location
}
