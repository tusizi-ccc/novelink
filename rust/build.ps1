param([ValidateSet('check','host','host-test')][string]$Mode = 'check')
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $zigPath = python -c "import ziglang,os;print(os.path.join(os.path.dirname(ziglang.__file__),'zig.exe' if os.name=='nt' else 'zig'))"
    if ($LASTEXITCODE -ne 0) { throw '缺少 Python ziglang 包' }
    $env:CARGO_ZIGBUILD_ZIG_PATH = $zigPath
    if ($Mode -eq 'check') {
        cargo-zigbuild check --workspace --locked --target x86_64-pc-windows-gnu
    } else {
        switch ($Mode) {
            'host' { cargo-zigbuild zigbuild --release --locked --target x86_64-pc-windows-gnu -p novelink-app }

            'host-test' { cargo-zigbuild test --locked --target x86_64-pc-windows-gnu --workspace }
        }
    }
    if ($LASTEXITCODE -ne 0) { throw "构建失败: $LASTEXITCODE" }
} finally { Pop-Location }
