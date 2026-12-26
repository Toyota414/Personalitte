# O que mudou

As versões do Smooth, de onde este programa veio, estão em [docs/smooth-changelog.md](docs/smooth-changelog.md).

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
