# O que mudou

As versões do Smooth, de onde este programa veio, estão em [docs/smooth-changelog.md](docs/smooth-changelog.md).

## 0.2.0

Traz tudo o que o Smooth 0.6 tem de novo. O que já era nosso continua: o Explorador, o Alt+Tab sem animação e o botão do Windows onde você quiser.

### Novo, vindo do Smooth 0.6

- O programa fala 16 idiomas. A escolha está em Configurações → Geral. O Explorador e o que é só nosso existem em português, polonês e inglês; nos
  outros idiomas essas partes aparecem em inglês.
- Um botão que mostra a área de trabalho, no canto da tela. Outro clique traz as janelas de volta. Ele vem desligado: ligue "Mostrar área de trabalho"
  em Configurações → Barra → Ilhas.
- O Alt+Tab mostra também a foto das janelas minimizadas.
- A tecla Windows e o Alt+Tab podem abrir os nossos também em jogos de tela cheia, conforme o que estiver em Configurações → Atalhos.
- Win+N abre as notificações, Win+Ctrl+V o volume de cada app, e Ctrl+Esc o Iniciar.
- Na lista do que você copiou, um botão apaga tudo o que não foi guardado, e a linha escolhida tem botões para copiar, guardar e apagar.
- Um clique na capa ou no título da música abre o player dela.
- Na lista de redes Wi-Fi, um botão procura de novo.
- Os limites do Claude aparecem sozinhos quando o app dele está no PC. Ligar também o Claude Code continua valendo a pena: os números chegam a cada
  resposta e com a hora em que renovam.

### Melhor

- A janela de configurações continua aberta enquanto você mexe em outras.
- Códigos de login que chegam em notificações não são gravados no disco, a menos que você guarde um.
- Os painéis abrem mais rápido, e as barras do player acompanham a música mesmo com o som baixo.

### Corrigido

- O Iniciar do Windows não deve mais abrir junto com o nosso em jogos como o Counter-Strike 2, com o PC ocupado ou com o PowerToys.
- Wi-Fi com WPA3 e redes antigas, brilho da tela na bateria e o som das notificações do Windows.
- Fechar uma janela no Alt+Tab não deixa mais um buraco no lugar dela.
- O Explorador podia continuar aberto por trás, sem nenhuma janela, depois de abrir um programa por ele. Agora sai sozinho em até três minutos.
- Uma cópia com mais de 500 arquivos fica inteira.
- Jogos da Steam aparecem uma vez só no Iniciar.

A lista completa, com o nome das mais de cinquenta pessoas que fizeram o Smooth 0.6, está em docs/smooth-changelog.md. Obrigado a todas elas!

## 0.1.0

A primeira versão, feita a partir do Smooth 0.5.

### Novo

- Um Explorador de Arquivos com a cara da barra: abas, busca, lista ou grade, arrastar e soltar, lixeira e desfazer.
- As pastas fixadas no Windows aparecem na lateral, na página inicial e no botão direito do ícone de pastas da barra.
- Enquanto o programa está aberto, as pastas abrem nele, também com Win+E e com "Abrir local do arquivo". Dá para desligar em
  Configurações → Explorador de Arquivos.
- Cada pasta guarda a sua própria ordem (nome, data, tipo ou tamanho). Em "Exibição e ordem" dá para usar a mesma em todas.
- 7-Zip e WinRAR direto no botão direito, para compactar e extrair, e "Abrir com" com a lista dos programas que servem.
- O pincel no alto da janela muda o visual: ilhas ou painel, preto ou vidro, cantos, tamanho, espaço e cor das pastas.
- Os limites do Claude chegam também do app e do VS Code, e não só do terminal. É só clicar uma vez em Conectar, em Configurações → Limites de IA.
  A leitura do histórico que o app do Claude guarda veio do Smooth 0.6.
- O botão do Windows fica onde você quiser: à esquerda ou à direita dos apps, ou sozinho em um canto da tela. A escolha está em
  Configurações → Barra.
- O programa abre em português.

### Mudou em relação ao Smooth 0.5

- O Alt+Tab abre na hora e sem animação. A janela escolhida fica mais clara, no lugar da moldura azul que deslizava.
- No Explorador, o destaque fica sempre embaixo do mouse, sem deslizar de um item para o outro.

### Corrigido em relação ao Smooth 0.5

- No Alt+Tab, um clique rápido podia abrir outra janela, e não a clicada. Agora vale sempre a que recebeu o clique, mesmo soltando o Alt antes do mouse.
- Depois de bloquear o PC com Win+L, o primeiro toque na tecla Windows abria o Iniciar do Windows. Agora abre o nosso.
- Se o Iniciar ou a pesquisa do Windows aparecerem por outro caminho, como um gesto do touchpad ou um programa aberto como administrador, eles
  fecham e o nosso entra no lugar.
