![Ícone do Apus](../../icons/apus-128.png)

# Apus

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · **Português (Brasil)** · [Русский](README.ru.md)

O Apus é um protótipo de emulador de terminal para Linux escrito em Rust com wgpu. Requer um ambiente gráfico compatível com Vulkan, Fontconfig (`libfontconfig.so.1`) e uma fonte monoespaçada. Para chinês e emojis coloridos, recomendamos Noto Sans CJK e Noto Color Emoji, respectivamente.

## Instalação

Baixe o pacote da sua distribuição em [GitHub Releases](https://github.com/rownix101/Apus/releases/latest). Execute `uname -m` para identificar a arquitetura. Para `x86_64`, escolha `amd64` e, para `aarch64`, escolha `arm64`. Execute o comando correspondente em um diretório que contenha apenas o pacote escolhido.

| Sistema | Comando de instalação |
| --- | --- |
| Debian / Ubuntu | `sudo apt install ./apus_*.deb` |
| Fedora | `sudo dnf install ./apus-*.rpm` |
| Arch Linux / Arch Linux ARM | `sudo pacman -U ./apus-*.pkg.tar.zst` |

Para verificar o pacote, baixe `SHA256SUMS` da mesma versão e execute `sha256sum --ignore-missing -c SHA256SUMS`. Após a instalação, inicie `apus` pelo menu de aplicativos ou pela linha de comando.

## Executar a partir do código-fonte

Use uma versão estável do Rust com suporte à edição 2024.

```sh
cargo run --locked
# Ou especifique um programa e seus argumentos
cargo run --locked -- /bin/bash --noprofile --norc
```

Por padrão, o Apus abre seu shell. Use a roda do mouse ou Shift + PageUp / PageDown para navegar pelo histórico. Digitar leva de volta ao fim. Há suporte à entrada básica de teclado, confirmação pelo IME, cores ANSI, cores de 24 bits, caracteres chineses de largura dupla e sincronização do tamanho da janela.

Use `Ctrl++` ou `Ctrl+=` para ampliar o texto, `Ctrl+-` para reduzir e `Ctrl+0` para restaurar. Também é possível segurar `Ctrl` ao rolar a roda ou o touchpad. O zoom de 60% a 240% vale para todas as abas e painéis da janela. A barra de abas, os títulos dos painéis e o painel de comandos mantêm o tamanho.

Arraste com o botão esquerdo para selecionar texto. Clique duas vezes para selecionar uma palavra ou três para selecionar a linha lógica inteira, incluindo quebras automáticas. Continue arrastando para ampliar a seleção por palavras ou linhas. `Ctrl+Shift+C` copia para a área de transferência do sistema e `Ctrl+Shift+V` cola no painel atual. No modo de colagem delimitada, várias linhas são enviadas de uma vez. Clique no corpo do terminal para limpar a seleção. Em aplicativos que capturam o mouse, segure `Shift` ao arrastar ou clicar duas ou três vezes. `Ctrl+C` continua sendo enviado ao programa.

Ao passar o ponteiro sobre um link HTTP ou HTTPS, aparece um sublinhado ondulado. Clique com o botão esquerdo para abrir no navegador padrão ou arraste para selecionar texto. Segure `Shift` para desativar links temporariamente. URLs com quebra automática e links web OSC 8 são aceitos. Instale `xdg-utils` para obter `xdg-open`. Aplicativos que capturam o mouse tratam os próprios cliques.

Novas sessões definem `TERM_PROGRAM=apus` e `TERM_PROGRAM_VERSION` para o Fastfetch exibir a versão da compilação no campo Terminal.

TUIs com o mouse ativado, como o Neovim com `:set mouse=a`, recebem cliques, arrastos e rolagem da roda e do touchpad. Um toque simula o botão esquerdo e deslizar um dedo na vertical simula a roda. Segure Shift ao rolar para consultar o histórico. Com o mouse desativado, a tela normal percorre o histórico. Na tela alternativa, o modo de rolagem alternativa converte a rolagem nas setas para cima e para baixo.

Por padrão, a roda e as mudanças de página usam uma transição de 140 ms. A rolagem por pixels acompanha o dedo. Por 100 ms após digitação, Backspace, Delete, Enter, Tab, confirmação pelo IME ou colagem, o cursor segue o eco imediatamente. As setas restauram a animação na hora. O cursor acelera e desacelera, percorrendo cerca de 65% de uma célula nos primeiros 30 ms de um movimento de 60 ms. Deslocamentos longos ou entre linhas duram até 110 ms. Repetir a seta mantém a velocidade na mesma direção. Se as setas horizontais, Home, End ou as teclas de página alterarem o conteúdo, as telas se fundem por 120 ms. No histórico, essas teclas voltam suavemente ao fim e a digitação volta imediatamente. O redesenho contínuo para ao fim das animações.

## Comandos do shell

Em uma sessão interativa de Bash, Zsh ou fish iniciada pelo Apus, digite `apus` e um espaço. Pressione Tab para completar subcomandos, temas ou direções de divisão. Por exemplo, Tab completa `apus theme pa` como `apus theme paper`. Scripts temporários da sessão carregam as sugestões sem alterar a configuração do usuário.

| Comando | Função |
| --- | --- |
| `apus help` | Mostrar uso e atalhos |
| `apus theme list` | Listar temas internos e personalizados |
| `apus theme paper` | Aplicar paper a todas as janelas do processo e salvar a escolha |
| `apus split right` | Abrir um shell ao lado do painel de origem nas direções `left`, `right`, `top` ou `bottom` |
| `apus tab new` | Abrir uma aba na janela de origem |

`apus help` e `apus theme list` também funcionam em terminais externos. Os demais subcomandos acessam o processo atual por um socket Unix privado. Executar `apus` sozinho inicia outra instância. Para executar um programa com o nome de um subcomando, informe o caminho.

## Temas

![Painel de temas do Apus com prévia de midnight](../themes.png)

Pressione `Ctrl+Shift+P` ou clique no tema à direita da barra de abas para abrir o painel de comandos. Use `↑` / `↓` para ver a prévia na janela atual. Pressione `Enter` ou clique na linha do tema para aplicar a todas as janelas do processo. `Esc` cancela. Enquanto o painel estiver aberto, a entrada não vai para o shell.

- `theme list` mostra os temas e amostras das cores.
- `theme paper` ativa o tema claro. Também é possível digitar `theme pa`, completar com `Tab` e confirmar com `Enter`.
- `theme midnight` restaura o azul-escuro padrão. Há ainda `iris` em roxo, `pine` em verde-escuro e `ember` em marrom quente.

O tema controla a barra de abas, os títulos dos painéis, as cores padrão do texto e do fundo e as primeiras 16 cores ANSI. As cores 16–255 e as de 24 bits definidas pelos aplicativos permanecem iguais.

### Configuração global e recarga automática

O Apus monitora `~/.config/apus/config.toml` e `~/.config/apus/themes/`. Se `$XDG_CONFIG_HOME` for um caminho absoluto, o diretório de configuração será `$XDG_CONFIG_HOME/apus/`. Salvar atualiza todas as janelas sem interromper o shell nem os programas em execução.

Na inicialização, o monitoramento via inotify começa antes da leitura da configuração. Em repouso e ao redesenhar, só se usam os temas na memória. Normalmente apenas arquivos alterados são relidos. Uma troca de diretório ou estouro da fila de eventos provoca nova varredura. Listas e sugestões internas consultam os temas do processo por um socket local. Consultas externas e `apus --check-config` leem o disco.

[config.toml](../config.toml) aceita três campos opcionais. Coloque o arquivo [dusk.toml](../themes/dusk.toml) do exemplo no subdiretório `themes/` ao lado da configuração.

```toml
# ~/.config/apus/config.toml
theme = "dusk"
show_tabs = false
language = "auto"
```

- `theme` escolhe o tema inicial e muda imediatamente ao ser editado. Se omitido, vale a última escolha salva pelo painel ou por comando. Sem registro válido, vale `midnight`. A troca manual não altera o TOML.
- `language` define o idioma da interface, ajuda, erros e resumo de validação. Salvar atualiza o idioma sem alterar o do shell. Valores disponíveis abaixo. `zh-CN` (chinês simplificado), `zh-TW` (chinês tradicional), `en` (inglês), `ja` (japonês), `ko` (coreano), `es` (espanhol), `fr` (francês), `de` (alemão), `pt-BR` (português do Brasil), `ru` (russo).
  - O padrão `auto` usa o primeiro valor não vazio de `LC_ALL`, `LC_MESSAGES` e `LANG`, nessa ordem. Se o idioma do sistema for desconhecido, o Apus usa inglês. Definir manualmente um idioma sem suporte gera erro de configuração.
  - São aceitas variantes regionais como `ja_JP.UTF-8` e `es-419`. `zh-TW`, `zh-HK` e `zh-MO` usam chinês tradicional. As demais regiões chinesas usam chinês simplificado por padrão. A indicação explícita de `zh-Hans` ou `zh-Hant` prevalece sobre a região.
- `show_tabs` tem como padrão `true`. Use `false` para ocultar a linha superior inteira. Os títulos dos painéis, os atalhos de abas e o painel de temas com `Ctrl+Shift+P` continuam disponíveis.

### Arquivos de tema

Os [cinco temas internos](../../themes/) e os temas personalizados usam o mesmo formato TOML. Os internos são incorporados ao executável durante a compilação e dispensam instalação separada. Para alterar um tema, copie-o para seu diretório de temas com outro nome ou herde a paleta com `base` e defina só as cores desejadas.

Salve cada tema em `themes/<name>.toml`. O nome aceita de 1 a 58 letras ASCII, números, hífens ou sublinhados e não diferencia maiúsculas de minúsculas. Os nomes internos e `list` são reservados. Use `apus theme dusk` para trocar ou `Ctrl+Shift+P` para visualizar as cores e `Enter` para aplicar fonte, tamanho e animações.

```toml
# ~/.config/apus/themes/dusk.toml
base = "iris"
font = "monospace"
cell_width = 11

[colors]
background = "#161421"
foreground = "#e9e4f6"
accent = "#eab0ca"

[motion]
enabled = true
cursor_ms = 50
cursor_max_ms = 100
scroll_ms = 100
return_ms = 160
page_ms = 90
tab_ms = 120
```

- `base` indica o tema interno a herdar, por padrão `midnight`. Cores omitidas vêm da base. `[colors]` também aceita `bar`, `surface`, `muted` e uma matriz `ansi` na ordem dos índices 0–15. Use `"#RRGGBB"` para todas as cores.
- `font` usa `monospace` por padrão. Aceita o nome de uma família monoespaçada instalada. Consulte a lista com `fc-list : family`. `cell_width` varia de 6 a 24 pixels físicos, com padrão 10 e altura proporcional. `Ctrl+0` restaura o tamanho do tema.
- Os tempos de `[motion]` estão em milissegundos. `enabled = false` desliga todas as animações e mantém a rolagem direta do touchpad. Veja os padrões abaixo.

| Campo | Padrão | Efeito |
| --- | ---: | --- |
| `cursor_ms` | 60 | Movimento de uma célula. Use 0 para desligar a animação do cursor |
| `cursor_max_ms` | 110 | Duração máxima em movimentos longos, no mínimo `cursor_ms` |
| `scroll_ms` | 140 | Rolagem da roda e de página |
| `return_ms` | 180 | Retorno do histórico ao fim |
| `page_ms` | 120 | Transição entre páginas durante a navegação |
| `tab_ms` | 140 | Reordenação das abas e movimento do indicador ativo |

### Verificar a configuração

`apus --check-config` valida a configuração principal e todos os temas sem abrir uma janela. Em caso de erro, mostra caminho e motivo, inclui a linha para falhas de análise e retorna o código 1. Janelas abertas exibem um aviso no topo. Pressione `Esc` para dispensá-lo. Arquivos inválidos mantêm os últimos ajustes válidos. Corrigir e salvar remove o aviso automaticamente.

## Abas, painéis e janelas

Clique em `+` na barra ou pressione `Ctrl+Shift+T` para abrir um shell. O programa especificado na inicialização só roda na primeira aba. `Ctrl+Tab` avança e `Ctrl+Shift+Tab` volta uma aba. De `Alt+1` a `Alt+9`, selecione as abas 1–9 a partir da esquerda. Se o número não existir, a seleção permanece. Clique em um painel para dar foco e pressione `Ctrl+Shift+W` para fechá-lo.

- **Rolar a barra de abas** Se houver muitas abas, role na vertical ou horizontal sobre a barra com a roda ou o touchpad sem trocar de sessão. Os atalhos trazem a aba selecionada para a área visível.
- **Redimensionar** Arraste o divisor vertical entre painéis lado a lado ou o horizontal entre painéis empilhados. Divisões aninhadas são independentes e mantêm a proporção ao redimensionar a janela.
- **Maximizar temporariamente** `Ctrl+Shift+Z` expande o painel ativo para ocupar a aba inteira. Pressione novamente para restaurar. As outras sessões continuam rodando. Cada aba guarda seu estado. Adicionar ou remover painéis restaura as divisões.
- **Fechar janela** O botão de fechar ou `Alt+F4` verifica todas as abas e painéis. Se houver um programa em primeiro plano, tarefas em segundo plano ou dúvida sobre a ociosidade do shell, aparece uma confirmação com Cancelar selecionado. `Esc` volta, `Tab` seleciona Fechar e `Enter` confirma. O fechamento de abas ou painéis individuais permanece igual.
- **Fechar aba** Clique em `×` à direita para encerrar todos os terminais da aba, inclusive os divididos. Fechar uma aba em segundo plano mantém a atual. Fechar a última fecha a janela.
- **Dividir** Arraste outra aba para o terminal atual e solte perto de uma das quatro bordas. Um destaque translúcido na cor de realce do tema mostra a área futura e um contorno delimita o novo painel ou grupo. Solte outras abas nos painéis existentes para aninhar divisões.
- **Restaurar e ordenar** Arraste o título do painel para a barra para criar uma aba independente. Arraste abas ao longo da barra para reordená-las. `Esc` cancela o arrasto.
- **Separar e mesclar** Fora da barra, mova a aba dentro da janela para visualizar divisões. Ao arrastar uma aba ou título para fora da janela, uma janela independente acompanha o ponteiro. Solte para mantê-la. Em outra janela do mesmo processo, solte na barra para juntar como aba ou no conteúdo para dividir. A aba leva todo o grupo e o título leva só o terminal. Mover a última aba fecha a janela vazia.

A movimentação preserva PTY, processos filhos e histórico. Fechar uma janela encerra todos os terminais dela. O padrão prioriza Wayland nativo. No X11, usam-se coordenadas globais. `APUS_BACKEND=x11` força X11 ou XWayland.

No Wayland, o arrasto entre janelas usa coordenadas locais do compositor. O acompanhamento em tempo real exige `xdg_toplevel_drag_v1`. Sem a extensão, ainda é possível soltar em outras janelas do processo, mas o compositor pode cancelar a operação na área de trabalho. `Ctrl+Shift+M` move o painel atual para a barra da outra janela do Apus usada mais recentemente.

## Fluxo de dados

1. `main.rs` coleta eventos da janela com winit. alacritty_terminal processa a saída em ordem na thread da PTY. Avisos de redesenho repetidos no quadro são agrupados e respostas de protocolo são encaminhadas diretamente.
2. `screen.rs` compara caracteres, cores e estilos nas áreas informadas pelo terminal e libera o bloqueio. Ao rolar, gira a grade circular e verifica o conteúdo para reutilizar linhas inalteradas. A animação do cursor marca só a posição antiga e a nova.
3. `font.rs` compartilha fontes já analisadas. Até 4 threads Rayon expandem em paralelo grandes lotes de contornos novos. As posições do atlas são atribuídas por ordem de aparição. Glifos ausentes do cache são enviados em lotes.
4. A barra e os painéis da mesma janela compartilham o pipeline de computação para rasterizar glifos, com atlas separados. `raster.wgsl` seleciona arestas que cruzam cada linha de varredura e calcula o preenchimento pela regra de enrolamento não nulo com amostragem de subpixels 4×4. A cobertura fica em um buffer de armazenamento da GPU com a posição 0 vazia. No tamanho padrão, o atlas cresce de 128 para 8192 posições de 20×22, com 1 byte por pixel e até cerca de 3.44 MiB. Bitmaps coloridos são alocados à parte.
5. `screen.rs` verifica repetições em grupos de 8 células em x86-64 com AVX2 ou ARM64 com NEON. Grupos adjacentes idênticos são empacotados uma vez. Um cache de glifos com mapeamento direto de 512 entradas evita consultar a tabela hash em caso de acerto. Menos de 32 células ou CPUs sem suporte usam o caminho escalar. `gpu.rs` combina atualizações adjacentes. Cada célula da GPU guarda em 8 bytes o ID do glifo, duas cores de 24 bits e bits de estilo. Para alterações dispersas, `scatter.wgsl` grava em paralelo vários trechos enviados juntos.
6. `display.wgsl` redesenha só as regiões alteradas em uma textura persistente e a GPU copia as linhas visíveis para a imagem da janela. Mudanças de tela inteira e transições desenham o quadro completo diretamente. A exibição normal dispensa ler os dados de volta da GPU.

## Pipeline assíncrono de CPU e GPU

No padrão `APUS_PIPELINE=auto`, uma thread dedicada envia comandos e apresenta o quadro se algum painel enviar pelo menos 128 bytes de grade ou adicionar pelo menos 16 glifos. A thread principal continua processando eventos, capturando o próximo quadro e preparando glifos. Ela envia diretamente as atualizações pequenas. `APUS_PIPELINE=0` desativa a thread e `APUS_PIPELINE=1` força seu uso em cada quadro. Se a criação falhar, o envio direto assume automaticamente.

Cada janela mantém no máximo um quadro aguardando as chamadas de envio e apresentação. O envio anterior é recolhido antes de escrever nos buffers do quadro seguinte, reconfigurar a cadeia de troca ou fechar a janela. O desenho normal não espera a GPU ficar ociosa.

## Reutilização de buffers de envio à GPU

No padrão `APUS_UPLOAD=ring`, cada renderizador aloca sob demanda 3 espaços temporários de até 2 MiB cada. Grade, alterações dispersas, tarefas de glifos e contornos compartilham o espaço do quadro. A reutilização exige que a GPU termine a leitura e o remapeamento tenha sucesso. Se os espaços estiverem ocupados ou forem pequenos, o envio usa a fila diretamente. Buffers de destino e grupos de associação de tarefas e contornos também são reutilizados. O espaço de contornos cresce conforme necessário.

`APUS_UPLOAD=reuse` reutiliza só os buffers de destino e grupos de associação dos glifos. `APUS_UPLOAD=legacy` restaura o caminho original. Os três modos aceitam `APUS_PIPELINE`. Em `APUS_STATS=1`, `staged_bytes` inclui o preenchimento de alinhamento da área temporária.

## Buffer de histórico

Cada terminal mantém 10 000 linhas por padrão. A rolagem costuma reservar índices em lotes de 1 000 e alocar células sob demanda. Os terminais compartilham uma thread de fundo que inicia quando necessário para preparar linhas vazias. Cada leitor usa uma fila circular própria de um produtor e um consumidor, com meta de 96 KiB e 2 a 48 linhas. A reposição acompanha o consumo durante a rolagem contínua. Quando a fila esvazia, a thread continua verificando a demanda por 32 microssegundos após reabastecer para reduzir esperas em rajadas. Após cerca de 4 ms com a fila cheia, pausa até a próxima retirada. Se não houver linha pronta, a thread atual a aloca. O histórico cheio reutiliza as linhas em ciclo.

## Desempenho

### Medições do Apus e do kitty

| Teste | Apus | kitty |
| --- | ---: | ---: |
| Inicialização até o primeiro envio de conteúdo da janela principal | 72.70 ms | 136.74 ms |
| XWayland, tecla até mudança da cor de fundo (P50 / P95) | 0.78 / 1.05 ms | 0.75 / 1.12 ms |
| Linhas vazias, ida e volta pela PTY por linha rolada | 17.3 µs | 711.8 µs |
| Texto curto, ida e volta pela PTY por linha rolada | 17.3 µs | 1,106.9 µs |
| Rolagem em lote de 50 000 linhas vazias com histórico cheio | 1.31 ms | 15.53 ms |
| Rolagem em lote de 50 000 linhas curtas com histórico cheio | 4.71 ms | 15.99 ms |
| PSS do terminal (antes do texto curto / após 10 000 linhas) | 26.1 / 49.9 MiB | 70.9 / 102.5 MiB |

| Vazão da PTY (MiB/s, maior é melhor) | Apus | kitty |
| --- | ---: | ---: |
| ASCII | 278.3 | 232.8 |
| Logs em chinês e inglês | 211.3 | 139.1 |
| Sequências de controle CSI | 148.7 | 83.2 |
| Chinês contínuo com quebra automática | 228.6 | 146.4 |
| Idiomas misturados | 217.8 | 142.3 |
| Emojis compostos | 139.7 | 102.3 |

[Ambiente, metodologia e comandos para repetir os testes](../benchmarks.md)

## Verificação

```sh
cargo test --locked
# Inclui leitura da memória Vulkan e edição interativa no shell. Requer fontes chinesas e latinas, Noto Color Emoji, Bash, Zsh e fish 4.x
cargo test --locked -- --include-ignored
cargo clippy --locked --all-targets --all-features -- -D warnings
```

## Texto, entrada e recuperação

- A célula padrão mede 10×22 pixels físicos. Caracteres combinados são normalizados em NFC e o Rustybuzz posiciona as marcas restantes na célula. O negrito usa o glifo correspondente do Fontconfig ou, na ausência dele, o normal.
- `vendor/alacritty_terminal` se baseia na versão 0.26.0. O terminal guarda os pontos de código seguintes de um emoji na primeira célula e preserva a sequência ao copiar. Famílias comuns, profissões, tons de pele, bandeiras, teclas e corações vermelhos com VS16 ocupam duas colunas cada. Por exemplo, `A👨‍👩‍👧‍👦B` ocupa quatro. Preserve essa alteração e repita os testes ao atualizar a dependência.
- Para Bash, Zsh e fish, scripts temporários da sessão são carregados por `PROMPT_COMMAND`, `ZDOTDIR` e `XDG_DATA_DIRS` sem alterar a configuração do usuário. Por padrão, Backspace e Delete apagam emojis inteiros, inclusive com os atalhos padrão do autopair do fish. Ao editar texto não ASCII, Bash e Zsh chamam o executável atual do Apus por um pipe para calcular limites de grafemas. O Zsh ativa `COMBINING_CHARS`. O Bash desativa `bind-tty-special-chars` do Readline para o Backspace padrão, evitando redefinir teclas a cada prompt. Também desativa o destaque da região ativa (`enable-active-region`) para evitar desalinhamentos breves quando o destaque se move em colagens rápidas. A colagem delimitada permanece ativa.
- Na tela normal em modo de colagem delimitada, o Apus identifica o shell pelo grupo de processos em primeiro plano e converte a posição do cursor conforme a largura calculada pelo shell. Na edição, preserva as linhas lógicas. Na exibição e cópia, redistribui sequências quebradas conforme a largura e mantém o cursor após o caractere combinado. Um fish aninhado também carrega os atalhos de exclusão. Atalhos personalizados, variáveis de inicialização sobrescritas, scripts ignorados ou um ambiente limpo podem impedir a integração. A tela alternativa mantém o comportamento do cursor.
- Há suporte às sequências comuns de modificadores xterm para F1–F12, setas, Home, End, Insert, Delete e teclas de página. Os atalhos do Apus têm prioridade.
- Se houver perda inesperada do dispositivo ou da superfície de renderização, a janela tenta reconstruir os recursos da GPU preservando PTY, processos filhos e histórico. Em caso de falha na inicialização, tenta novamente após uma pausa.

## Limitações atuais

- Cada célula exibe até os primeiros 32 pontos de código adicionais. Cada processo registra 16384 combinações distintas. Além disso, novas combinações usam só o primeiro ponto. Não há modelagem complexa de texto entre células. Emojis dependem dos bitmaps PNG da fonte e podem ser monocromáticos. Se faltarem, usam-se contornos, caracteres base ou símbolos de substituição. Alguns shells e TUIs calculam larguras próprias e podem perder a sincronia na edição. Para comandos maiores que a área visível do editor, só é possível redistribuir o que o shell ecoa. O histórico preserva a disposição original das linhas.
- Cada renderizador armazena até 8191 glifos não vazios, contando normais e negritos separadamente. Se faltar capacidade ou espaço no buffer de contornos por lote do dispositivo, glifos sem alocação aparecem como quadrados vazados.
- O suporte ao protocolo de teclado Kitty é parcial. A recuperação da GPU foi verificada com notificações simuladas. Ainda falta testar reinicializações reais do driver. As medições de entrada cobrem só X11 / XWayland e não incluem toda a latência da tecla física até a emissão de luz pela tela.

## Lançamentos

O GitHub Actions compila, testa e empacota em executores nativos x86_64 e ARM64 com Ubuntu 26.04. Os artefatos ficam disponíveis no fluxo após envios à main, pull requests e execuções manuais. Uma tag igual à versão do Cargo.toml, como `v0.2.0`, publica um GitHub Release apenas se as duas arquiteturas tiverem sucesso.

Desenvolvimento e testes usam Rust estável. O perfil `dist` prioriza velocidade para Apus, alacritty_terminal e vte e tamanho para as demais dependências e a biblioteca padrão. A distribuição usa LTO completo, remove símbolos e rastreamentos da biblioteca padrão e aborta em caso de panic. Em máquinas com glibc 2.36 ou superior, o empacotamento também comprime as realocações relativas com RELR. Esses pacotes exigem um carregador dinâmico compatível. Para investigar falhas, use a compilação de desenvolvimento.

O empacotamento local requer Python 3.11+ e nFPM 2.49.2. Os comandos abaixo gravam os pacotes da arquitetura atual em `dist/`.

```sh
rustup toolchain install nightly-2026-12-26 --profile minimal --component rust-src
packaging/build.sh
```

## Licença

O Apus usa exclusivamente a [Licença Pública Geral GNU versão 3](../../LICENSE) (`GPL-3.0-only`). Os componentes de terceiros em `vendor/` mantêm as respectivas licenças.
