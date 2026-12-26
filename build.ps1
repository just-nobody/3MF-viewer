param([string]$Rust)
function Find-Cargo($path) {
    if (-not $path) { return }
    foreach ($sub in 'cargo\bin', 'bin', '.') {
        $file = [IO.Path]::Combine($path, $sub, 'cargo.exe')
        if (Test-Path -LiteralPath $file -PathType Leaf) { return (Resolve-Path -LiteralPath $file).ProviderPath }
    }
}

$cargo = Find-Cargo $Rust
while (-not $cargo) {
    if ($Rust) { Write-Host "Rust not found: $Rust" -ForegroundColor Yellow }
    $Rust = (Read-Host 'Enter patch to Rust folder (leave epmty to cancel)').Trim().Trim('"')
    if (-not $Rust) { Write-Host 'Canceled'; exit 1 }
    $cargo = Find-Cargo $Rust
}
$bin = Split-Path $cargo
$root = Split-Path (Split-Path $bin)
if (Test-Path -LiteralPath "$root\rustup\toolchains") { $env:RUSTUP_HOME = "$root\rustup"; $env:CARGO_HOME = "$root\cargo" }
$env:PATH = "$bin;$env:PATH"

& $cargo build --release --quiet --manifest-path "$PSScriptRoot\Cargo.toml"
if ($LASTEXITCODE) { throw 'build failed' }
$dir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "$PSScriptRoot\target" }
$exe = "$PSScriptRoot\3mf-viewer.exe"
Copy-Item "$dir\release\viewer3mf.exe" $exe -Force
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Res {
  [DllImport("kernel32", CharSet=CharSet.Unicode, SetLastError=true)] public static extern IntPtr BeginUpdateResource(string f, bool d);
  [DllImport("kernel32", SetLastError=true)] public static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr name, ushort lang, byte[] data, int n);
  [DllImport("kernel32", SetLastError=true)] public static extern bool EndUpdateResource(IntPtr h, bool discard);
}
'@
$png = [IO.File]::ReadAllBytes("$PSScriptRoot\icon.png")
$group = [byte[]](0,0,1,0,1,0, 0,0,0,0,1,0,32,0) + [BitConverter]::GetBytes([int]$png.Length) + [byte[]](1,0)
$h = [Res]::BeginUpdateResource($exe, $false)
$ok = $h -ne [IntPtr]::Zero -and [Res]::UpdateResource($h, [IntPtr]3, [IntPtr]1, 0, $png, $png.Length) -and
      [Res]::UpdateResource($h, [IntPtr]14, [IntPtr]1, 0, $group, $group.Length) -and [Res]::EndUpdateResource($h, $false)
if (-not $ok) { throw 'icon embedding failed' }
