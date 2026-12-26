# Publica uma versão nova. Quem usa o programa recebe o aviso dentro dele e atualiza com um clique.
#
#   1. Escreva no CHANGELOG.md o que mudou, abaixo de um título com o número:   ## 0.2.0
#   2. powershell -ExecutionPolicy Bypass -File .\publish.ps1 0.2.0
#
# O GitHub monta o .exe e cria a versão sozinho (.github\workflows\release.yml). Leva uns minutos.
param([Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
function Run { $c, $rest = $args; & $c @rest; if ($LASTEXITCODE) { throw "Parou em: $args" } }

$repo = [regex]::Match((Get-Content brand.toml -Raw -Encoding UTF8), '(?m)^\s*repo\s*=\s*"([^"/]+/[^"/]+)"').Groups[1].Value
if (-not $repo) { throw 'Escreva em brand.toml o repositório de onde as pessoas atualizam: repo = "usuario/repositorio"' }
if ((git remote get-url origin) -notmatch "$([regex]::Escape($repo))(\.git)?$") { throw "Este código ainda não aponta para o seu repositório. Rode: git remote set-url origin https://github.com/$repo.git" }
if (git tag --list "v$Version") { throw "A versão $Version já existe." }

$log = (Get-Content CHANGELOG.md -Raw -Encoding UTF8) -replace "`r", ''
$mine = [regex]::Match($log, '(?ms)^## ' + [regex]::Escape($Version) + '[^\n]*\n(.*?)(?=^## |\z)')
if (-not $mine.Groups[1].Value.Trim()) { throw "Escreva no CHANGELOG.md o que mudou, abaixo de: ## $Version" }

$path = Join-Path $PSScriptRoot 'Cargo.toml'
$text = [IO.File]::ReadAllText($path)
[IO.File]::WriteAllText($path, ([regex]'(?m)^version = "[^"]*"').Replace($text, "version = `"$Version`"", 1))
Run cargo update --workspace --quiet
Run cargo test --workspace --quiet

Run git add -A
if (git status --porcelain) { Run git commit -m "Version $Version" }
Run git tag "v$Version"
Run git push origin HEAD
Run git push origin "v$Version"
Write-Host "Enviado. Daqui a alguns minutos a versão $Version chega a todo mundo."
