# Build a standalone distribution without running any release or upload step.
$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "..")
try {
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) { throw "Rust build failed" }
    $target = (cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).target_directory
    $stage = Join-Path $target ("package-" + [guid]::NewGuid())
    $app = New-Item -ItemType Directory -Path (Join-Path $stage "AccessiClock")
    Copy-Item (Join-Path $target "release/accessiclock.exe") (Join-Path $app.FullName "AccessiClock.exe")
    Copy-Item "src/accessiclock/clocks" $app.FullName -Recurse
    Copy-Item "README.md","docs/packs.md" $app.FullName
    $process = Start-Process -FilePath (Join-Path $app.FullName "AccessiClock.exe") -ArgumentList "--portable","--smoke-test" -PassThru
    $trace = Join-Path ([System.IO.Path]::GetTempPath()) ("accessiclock-smoke-" + $process.Id + ".log")
    $finished = $process.WaitForExit(30000)
    if (Test-Path $trace) { Get-Content $trace }
    if (!$finished) {
        $process.Refresh()
        Write-Host "Blocked window: $($process.MainWindowTitle)"
        $process.Kill()
        throw "Packaged clock timed out"
    }
    if ($process.ExitCode -ne 0) { throw "Packaged clock smoke test failed" }
    New-Item -ItemType Directory -Path dist -Force | Out-Null
    Compress-Archive -Path $app.FullName -DestinationPath "dist/AccessiClock-Windows.zip" -Force
} finally {
    Pop-Location
}
