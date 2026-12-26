# Monta o programa com o nome escrito em brand.toml e deixa o .exe pronto na pasta dist.
#
#   powershell -ExecutionPolicy Bypass -File .\pack.ps1          só monta
#   powershell -ExecutionPolicy Bypass -File .\pack.ps1 -Run     monta e abre, no lugar do que estiver rodando
param([switch]$Run)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Falta o Rust. Baixe em https://rustup.rs e abra outro terminal.' }

$line = Get-Content brand.toml -Encoding UTF8 | Where-Object { $_ -match '^\s*name\s*=' } | Select-Object -First 1
$name = ($line -split '=', 2)[1].Trim().Trim('"').Trim()
# A mesma regra de crates\core\brand.rs: o GitHub troca as outras letras nos nomes de arquivo.
$file = $name -creplace '[^A-Za-z0-9_-]', ''
if (-not $file) { $file = 'app' }

# Sem isto, o .exe levaria os nomes das pastas de quem montou.
$home_ = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$before = $env:CARGO_ENCODED_RUSTFLAGS
$flags = @("$env:RUSTFLAGS" -split ' ' | Where-Object { $_ }) + "--remap-path-prefix=$home_=cargo" + "--remap-path-prefix=$PSScriptRoot=." + '-Clink-arg=/PDBALTPATH:app.pdb'
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
try { cargo build --release --locked -p smooth-shell } finally { $env:CARGO_ENCODED_RUSTFLAGS = $before }
if ($LASTEXITCODE) { throw 'Não compilou. O motivo está logo acima.' }

New-Item -ItemType Directory -Force dist | Out-Null
$exe = Join-Path $PSScriptRoot "dist\$file.exe"
if (Test-Path $exe) {
    # O Windows não deixa escrever por cima de um programa aberto, mas deixa trocar o nome dele.
    foreach ($old in @("$file.old.exe") + (1..9 | ForEach-Object { "$file.old$_.exe" })) {
        $old = Join-Path $PSScriptRoot "dist\$old"
        Remove-Item $old -Force -ErrorAction SilentlyContinue
        if (-not (Test-Path $old)) { Move-Item $exe $old; break }
    }
}
Copy-Item target\release\app.exe $exe
# Para qualquer um conferir se o que baixou é o original: sha256sum --check SHA256SUMS.txt
$sum = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'dist\SHA256SUMS.txt'), "$sum  $file.exe`n")
$mb = (Get-Item $exe).Length / 1MB
Write-Host ('Pronto: {0} ({1:N1} MB)' -f $exe, $mb)

if ($Run) {
    Start-Process $exe '--quit' -Wait
    Start-Process $exe
}
