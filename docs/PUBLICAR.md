# Nome e versões

Para quem cuida do programa, ou quer fazer o seu a partir dele. A licença pede que a sua versão também tenha o código aberto e diga de onde veio.

## Trocar o nome

O nome mora só em [`brand.toml`](../brand.toml). Troque ali e monte de novo:

```
powershell -ExecutionPolicy Bypass -File .\pack.ps1 -Run
```

Janelas, pastas, registro, textos e o nome do `.exe` mudam juntos. Se já houver gente usando com o nome antigo, escreva ele em `formerly`: as
configurações de cada pessoa passam para o nome novo. No mesmo arquivo, `language` diz em que idioma o programa abre. Só o README precisa ser trocado à mão. O ícone é [`crates/shell/res/smooth.ico`](../crates/shell/res/smooth.ico).

## Publicar versões

Uma vez só:

1. Crie um repositório **público** e vazio no GitHub.
2. Escreva `repo = "usuario/repositorio"` em `brand.toml`.
3. Aponte a sua cópia do código para ele:

```
git remote set-url origin https://github.com/usuario/repositorio.git
```

A cada versão nova:

1. Escreva no [`CHANGELOG.md`](../CHANGELOG.md) o que mudou, abaixo de um título com o número, como `## 0.2.0`. É o texto que as pessoas leem dentro do
   programa antes de atualizar: diga o que elas vão notar, em frases simples.
2. Rode:

```
powershell -ExecutionPolicy Bypass -File .\publish.ps1 0.2.0
```

O GitHub testa, monta o `.exe` e publica, junto com o `SHA256SUMS.txt`, que serve para conferir o arquivo baixado. O programa de cada pessoa procura versões novas a cada seis horas, avisa na barra e mostra o que mudou. Um clique em
*Atualizar agora* baixa, confere a soma SHA-256, troca o arquivo e reabre em um ou dois segundos. Se a versão nova não abrir, a antiga volta sozinha. Nada é
instalado sem esse clique.

Quem recebeu um `.exe` montado antes de existir o `repo` precisa baixar o próximo à mão.
