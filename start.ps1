# Run the Rust desktop application from a source checkout.
$ErrorActionPreference = "Stop"
Push-Location $PSScriptRoot
try {
    & cargo run --locked -- @args
    if ($LASTEXITCODE -ne 0) { throw "AccessiClock exited with code $LASTEXITCODE" }
} finally {
    Pop-Location
}
