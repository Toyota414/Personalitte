# Personalitte

Uma barra de tarefas, um menu Iniciar e um Explorador de Arquivos novos para o Windows 11, todos com a mesma cara. É um arquivo `.exe` só,
escrito em Rust: não precisa instalar, não usa navegador por dentro e não pede conta.

> **Este projeto é um fork do [Smooth](https://github.com/fursonek/smooth)**, criado por [fursonek](https://github.com/fursonek) e por
> [quem contribui com ele](https://github.com/fursonek/smooth/graphs/contributors). A barra, o menu Iniciar, os painéis e o motor de desenho são obra
> deles. Aqui entraram o Explorador de Arquivos, os limites do Claude a cada resposta também fora do terminal e alguns ajustes. O Smooth continua
> crescendo por conta própria, e esta versão já traz tudo do 0.6 dele. Se você gostou da barra, deixe uma estrela lá também.

![O Explorador de Arquivos em ilhas](docs/images/explorador.jpg)
![A barra](docs/images/barra.jpg)

| Menu Iniciar | Painel do dia |
|---|---|
| ![O menu Iniciar](docs/images/iniciar.jpg) | <img src="docs/images/inicio-do-dia.jpg" width="420" alt="Música, timer, bandeja, tarefas e calendário"> |

## Baixar

Cada versão pronta fica em [Releases](https://github.com/Toyota414/Personalitte/releases): é só baixar o `.exe` e abrir. Ele não tem assinatura digital, então o Windows pode avisar
na primeira vez. Para montar o seu a partir do código, veja [Para mexer no código](#para-mexer-no-código).

Para conferir se o arquivo que você baixou é o original, rode isto na pasta dele e compare com o `SHA256SUMS.txt` da mesma versão:

```powershell
(Get-FileHash .\Personalitte.exe).Hash.ToLower()
```

## Como usar

Abra o `.exe` e ele já funciona. Para fechar: clique com o botão direito na barra, ou *Configurações → Sobre → Sair*. A barra do Windows volta na hora.

| Comando | O que faz |
|---|---|
| `Personalitte.exe` | liga; se já estiver ligado, abre as configurações |
| `Personalitte.exe --try` | só para experimentar: fica ao lado da barra do Windows e não pega nenhuma tecla |
| `Personalitte.exe --files C:\Pasta` | abre só o Explorador, naquela pasta |
| `Personalitte.exe --quit` | fecha |
| `Personalitte.exe --restore` | traz a barra do Windows de volta, se algo der errado |
| `Personalitte.exe --install` | opcional: copia para os seus programas e cria um atalho |
| `Personalitte.exe --uninstall` | remove essa cópia |

**Iniciar com o Windows** é uma chave em *Configurações → Geral*, e também aparece na primeira vez que o programa abre. Se você mudar o `.exe` de
pasta, abra ele uma vez e o Windows passa a usar o lugar novo.

**O programa abre em português**, mesmo num Windows em outro idioma. São 16 idiomas, em *Configurações → Geral → Idioma*, ou o do
Windows. O Explorador e o que é só daqui existem em português, polonês e inglês; nos outros idiomas essas partes aparecem em inglês.

**O botão do Windows** pode ficar à esquerda ou à direita dos apps, ou sozinho em um dos cantos da tela. A escolha aparece na primeira abertura e
depois fica em *Configurações → Barra*. No canto, o menu Iniciar abre logo acima do botão, e dá para arrastar o botão de um lado para o outro.

**Atualizações:** o programa procura versões novas a cada seis horas, avisa na barra e mostra o que mudou. Um clique em *Atualizar agora* baixa, confere a soma
SHA-256, troca o arquivo e reabre em um ou dois segundos. Se a versão nova não abrir, a antiga volta sozinha. Nada é instalado sem esse clique.

## Explorador de Arquivos

- As pastas fixadas são as do próprio Windows, na mesma ordem. Fixar ou desafixar aqui vale lá também.
- Com o programa ligado, abrem nele: o ícone de pastas, <kbd>Win</kbd>+<kbd>E</kbd>, as pastas que outros programas abrem e "Abrir local do arquivo",
  com o arquivo já marcado.
- Copiar, mover, apagar e desfazer são feitos pelo Windows, com a lixeira e as perguntas de sempre.
- Cada pasta guarda a sua ordem. Se você puser Downloads por data, as outras continuam como estavam.
- Com o 7-Zip ou o WinRAR instalados, o botão direito compacta e extrai na hora. *Abrir com* já mostra os programas que servem para o arquivo.
- O pincel no alto da janela abre a personalização.

![O botão direito num arquivo compactado, o 7-Zip e a lista do Abrir com](docs/images/menu.jpg)

![A personalização, com a janela em painel](docs/images/personalizar.jpg)

| Teclas | |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd>, <kbd>Ctrl</kbd>+<kbd>W</kbd>, <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | nova aba, fechar aba, próxima aba |
| <kbd>Ctrl</kbd>+<kbd>N</kbd>, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> | nova janela, nova pasta |
| <kbd>Alt</kbd>+<kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> | voltar, avançar, pasta de cima |
| <kbd>Ctrl</kbd>+<kbd>L</kbd>, <kbd>Ctrl</kbd>+<kbd>F</kbd> | escrever o caminho, pesquisar |
| <kbd>F2</kbd>, <kbd>Del</kbd>, <kbd>Shift</kbd>+<kbd>Del</kbd> | renomear, lixeira, apagar de vez |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd>, <kbd>Ctrl</kbd>+<kbd>Y</kbd> | desfazer, refazer |
| <kbd>Ctrl</kbd>+roda do mouse, <kbd>Ctrl</kbd>+<kbd>+</kbd> <kbd>-</kbd> | tamanho dos ícones |
| <kbd>Alt</kbd>+<kbd>Enter</kbd>, <kbd>Shift</kbd>+<kbd>F10</kbd> | propriedades, menu |

### O que continua com o Windows

O programa não injeta nada no Explorer nem muda arquivos do sistema, para não quebrar a cada atualização do Windows. Por isso continuam como são: os
ícones da área de trabalho, as janelas de "Abrir" e "Salvar como", celulares e câmeras ligados no cabo, arquivos `.zip`, o Painel de Controle e a pergunta de
"substituir ou ignorar". As janelas do Explorador ainda não dizem os nomes das coisas para leitores de tela.

## Limites do Claude e do Codex

<img src="docs/images/limites.jpg" width="420" alt="Os limites do Claude e do Codex lado a lado">

O Codex aparece sozinho, e o Claude também, se o aplicativo dele estiver no PC. Para ter os números a cada resposta, e com a hora em que o limite renova,
escolha **Claude Code** em *Configurações → Limites de IA*. Isso põe uma extensão pequena no
Claude Code (em `~/.claude/skills/bar-limits`), que vale para o aplicativo, o VS Code e o terminal. As conversas que já estavam abertas ainda não
sabem dela: digite `/reload-plugins` nelas uma vez, ou feche o app do Claude e abra de novo. Os números chegam na próxima resposta do Claude.
Até lá aparece o último número que o próprio app do Claude guardou, com a idade dele. A extensão grava só as porcentagens e a hora em que o limite
renova, num arquivo no seu PC. Nenhuma senha ou sessão é lida, e escolher *App* ou *Desligado* apaga a extensão.

## Quanto pesa

| | Personalitte 0.2 |
|---|---|
| O arquivo `.exe` | 5 MB, com o Explorador e os 16 idiomas dentro (o Smooth 0.6, sem o Explorador, tem 4 MB) |
| Memória da barra | 17 MB parada, 27 MB depois de abrir o Iniciar |
| Memória do Explorador | 23 MB ao abrir, 57 MB passando por centenas de arquivos e fotos, 22 MB quando para |
| Tempo para uma pasta aparecer | 80 a 100 ms |
| Processador com o Explorador parado | nada |

Medido em 26 de dezembro de 2026, em um PC só. A memória é a que o Gerenciador de Tarefas mostra. Sem pasta aberta o Explorador
não ocupa nada, porque ele só existe enquanto há uma janela. No Gerenciador aparece também um segundo processo, de 0,1 MB: ele só espera, para devolver a barra do Windows se
o programa morrer. O `explorer.exe` do Windows continua aberto por baixo, porque é ele que cuida da área de trabalho.

## Privacidade

Não há conta nem telemetria. Configurações, notas, o que você copiou e tempo de tela ficam em `%LOCALAPPDATA%\Personalitte`, no seu PC. Só vão para a internet:

- a pergunta ao GitHub se há versão nova (dá para desligar em *Configurações → Sobre*);
- o que você mesmo ligar: clima (Open-Meteo), calendários `.ics`, contribuições públicas do GitHub e endereços de limites.

## Para mexer no código

É preciso ter o [Rust](https://rustup.rs) e as ferramentas de C++ do Visual Studio. [CONTRIBUTING.md](CONTRIBUTING.md) mostra como montar e testar, e
[docs/DESIGN.md](docs/DESIGN.md) explica como tudo funciona (os dois em inglês, como o código). Quer fazer a sua própria versão, com outro nome e com atualizações
suas? Está em [docs/PUBLICAR.md](docs/PUBLICAR.md).

## Licença

Este programa é uma versão modificada do [Smooth](https://github.com/fursonek/smooth) 0.6.0 (revisão `f8599a8`), alterada a partir de 26 de dezembro de 2026. O Explorador
de Arquivos, a extensão que passa os limites do Claude, os textos em `lang/own` e o arquivo de identidade foram acrescentados aqui; a barra, o Iniciar, as traduções e o resto são
obra de quem fez o Smooth.

Como o Smooth, ele é software livre sob a [GNU GPL, versão 3](LICENSE): pode usar, mudar, dar e vender, mas quem receber o programa tem direito ao código-fonte, sob a mesma
licença. `motion`, `shapes` e `compose` também podem ser usados sob MIT ou Apache 2.0. Clima por [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Projeto independente, sem ligação com a Microsoft, a Anthropic ou a OpenAI.
