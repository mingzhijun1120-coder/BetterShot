# Run from an interactive Windows desktop with Ctrl+Shift+Q available.
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo fmt --check
    if ($LASTEXITCODE) { throw 'Formatting check failed' }
    cargo clippy --release --locked --all-targets -- -D warnings
    if ($LASTEXITCODE) { throw 'Clippy failed' }
    cargo test --release --locked
    if ($LASTEXITCODE) { throw 'Unit tests failed' }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Release build failed' }
    $target = (cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json).target_directory
    if ($LASTEXITCODE) { throw 'Could not locate build directory' }
    $exe = Join-Path $target 'release/BetterShot.exe'
    $test = Start-Process -FilePath $exe -ArgumentList '--self-test' -PassThru
    if (!$test.WaitForExit(15000)) {
        $test.Kill()
        throw 'Desktop test timed out'
    }
    if ($test.ExitCode -ne 0) { throw "Desktop test failed ($($test.ExitCode))" }
    Write-Output 'Desktop test passed'
} finally {
    Pop-Location
}
