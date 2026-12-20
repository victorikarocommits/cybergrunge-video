# cybergrunge video

Editor de vídeo simplificado estilo CapCut/Clipchamp, em Rust (egui),
com a pilha de efeitos do cybergrunge inteira — e os que só existem
em vídeo. FFmpeg por baixo pra ler e exportar qualquer formato.

## Rodar

Windows: roda o `CybergrungeVideo-Setup-v1.exe` (instala na pasta do
usuário, sem pedir admin, com atalhos e desinstalador) ou abre o
`cybergrunge-video.exe` direto do zip. Sem janela de terminal — é só
o app. Se faltar o FFmpeg, o app mostra um botão **Baixar FFmpeg
agora** (baixa uma vez pra pasta do app). Se você já tem FFmpeg no
PATH, ele usa esse.

Compilar do código: `cargo build --release` (precisa da pasta `src/`
inteira junto do `Cargo.toml`; gera o app e o
`cybergrunge-video-updater`).

## Atualização automática

Igual ao cybergrunge: ao abrir, o app verifica a versão no GitHub
(github.com/victorikarocommits/cybergrunge-video) e, se tiver versão
nova, mostra **Atualização disponível**. Clicando em **Atualizar
agora**, o app fecha e o atualizador baixa o código novo, recompila
com o cargo, troca o `.exe` (o antigo fica como `.exe.bak`) e reabre
já atualizado. Precisa do Rust instalado (rustup.rs) pra recompilar;
sem ele, o app antigo continua funcionando e nada é apagado. O botão
**🔄** na barra de cima verifica na hora.

## Importar — tudo

Arrasta pra janela, clica em **+ Mídia** ou cola com **Ctrl+V**
(imagem da área de transferência ou caminho de arquivo):

- **Vídeo**: mp4, mkv, mov, webm, avi, wmv, flv, m4v, mpg, ts, 3gp, ogv…
- **Imagem**: jpg, png, webp, bmp, tiff, tga, avif, heic, psd, exr, svg…
  (entra com 5s, estica até 60s no corte)
- **GIF**: anima em loop pelo tempo que você deixar na timeline
- **Áudio/música**: mp3, wav, ogg, flac, m4a, aac, opus, wma, aiff…
  (vira visualizer: onda, espectro ou barras — troca no painel do clipe)

## Formatos

16:9 YouTube, 9:16 Reels/TikTok, **Spotify Canvas 1080×1920**
(9:16, o tamanho oficial do Canvas), 1:1 quadrado e 4:5 feed —
troca no seletor da barra de cima.

## Timeline

- **Ctrl+T** transforma a mídia do clipe selecionado: alças pra
  redimensionar, arrasta dentro pra mover, setas ajustam a posição,
  **Enter** confirma e **Esc** cancela (também tem sliders de escala
  e posição X/Y no painel do clipe)
- Arrasta o clipe pra reordenar, arrasta as bordas pra cortar
- Régua/clipe: clicar busca; **Espaço** play, **S** corta no playhead,
  **Delete** apaga, **Ctrl+Z** desfaz, **←/→** anda 1s (Shift = 5s)
- Velocidade 0.25x–4x, volume, fade in/out, transição de entrada
  (fade/flash/zoom/glitch/deslizar), enquadramento
  (preencher/ajustar/fundo blur), zoom do corte, girar, espelhar, reverso
- **❄ Congelar frame**: cria clipe de imagem parado no frame atual
- Texto/legenda com cor, fundo e animação (pulsar/glitch/subir/digitando)
- Ajustes de cor: brilho, contraste, saturação, exposição, gama,
  temperatura, tint, vibração, sombras, realces, pontos preto/branco, matiz
- Formatos: 16:9, 9:16, 1:1, 4:5

## Efeitos (pilha reordenável)

Clica em **+ efeito** pra colocar no fim da pilha — pode repetir o mesmo
efeito várias vezes. Na pilha: arrasta pelo **⠿** pra reordenar (ou ↑/↓),
⧉ duplica, ✕ tira, checkbox liga/desliga, slider é a intensidade.
A ordem importa: Limiar antes do RGB Split ≠ depois.

Categorias: **Distorção** (glitch, RGB split, VHS, VHS jitter, datamosh,
databending, pixel sort, onda, redemoinho, warp, derreter, fragmentar,
estilhaçar, rasgo, corrupção de sinal, holográfico, artefatos de
compressão, caleidoscópio, olho de peixe, ácido, matiz por linha…),
**Só vídeo** (eco/rastros, feedback zoom, fantasma, congelar quadros,
slitscan temporal, strobe, flicker, rolling shutter, zoom/motion blur),
**Cor e ajustes** (limiar, posterizar, exposição, níveis, curvas,
equilíbrio de cores, recoloração, temperatura, vibração, P&B, filtro de
fotos, misturador de canais, cor seletiva, sombras/realces, HDR,
equalizar, quantização, paletas Game Boy/CGA, dithering Bayer e
Floyd–Steinberg, meio-tom, ASCII, canais isolados, chroma key, desfoque,
nitidez, duotone/tritone/mapa de degradê, Sobel, relevo, solarizar…),
**Textura grunge** (granulado, grão de filme, scanlines, CRT completo,
estática de TV, poeira e arranhões, concreto, papel sujo, ferrugem,
xerox, fotocópia, tinta borrada, bordas desgastadas, vintage, papel
queimado, vinheta).

Presets de 1 clique na esquerda (VHS Quebrado, CRT Arcade, Eco Fantasma,
Feedback Infinito, Game Boy, Filme Antigo, Ácido Total…) e 🎲 aleatório.
Sem nenhum clipe, os presets rodam numa cena de teste animada — e o
preset escolhido entra no primeiro clipe importado.

## Exportar

**⬆ Exportar**: MP4 (H.264+AAC), WebM (VP9+Opus), GIF animado ou
MP3 (só o áudio da timeline). 720p/1080p, 30/60 fps, qualidade
alta/normal/leve. O áudio dos clipes vai junto, cortado e na velocidade
certa; imagem/GIF entram mudos.

Projeto salva/abre em JSON (**Salvar projeto**). Linha de comando:
`cybergrunge-video --render projeto.json saida.mp4` exporta sem abrir
a janela; `--probe arquivo` mostra o que o FFmpeg achou do arquivo.

## Limites honestos

- Prévia de clipe reverso tocando é aproximação (frame parado e
  exportação são exatos); áudio da prévia não toca em reverso.
- Áudio da prévia usa o `ffplay` (vem junto no download do FFmpeg).
- Efeito pesado empilhado em 1080p pode demorar pra exportar — é CPU,
  frame a frame, igual ao cybergrunge de foto.

## Identidade visual

Segue o manual Purple Cybergrunge: preto violeta `#09090D`, painéis
carvão `#15141B`, grafite violeta `#24212D`, roxo elétrico `#A855F7`
só em seleção/ação principal/indicador ativo, lavanda `#E9D5FF` em
detalhes, componentes retos (raio 2–4px), timeline técnica sem cores
aleatórias e preview com moldura discreta. 80% minimalismo, 20%
cybergrunge — DARK. RAW. PRECISE.

## Versionamento

Regra do Victor: **super mega atualização** sobe o primeiro número
(2.x → 3.0.0), **funcionalidade nova** sobe o meio (2.1.0) e
**correção de bug** sobe o fim (2.0.01, 2.0.02...).

## Interface (v2.1.0)

Layout estilo NOISE (referência do Victor): rail de ícones,
MEDIA LIBRARY com categorias e grade de miniaturas, preview central
com transporte, inspector com abas INSPECTOR/EFFECTS/AUDIO
(TRANSFORM com Position/Scale/Rotation/Opacity, BLEND MODE,
COLOR Exposure/Contrast), timeline com trilhas V3/V2/V1/A1/A2 e
forma de onda, tela inicial NOISE, configurações com cor de
destaque e exportação com RENDERING.../tempo decorrido/restante.

## Capa 3D (v2.2.0)

Botão **💿 Capa 3D** na barra superior: escolhe a imagem da frente
e a do verso, duração, número de voltas e tamanho da capa — o app
gera na hora o clipe da capa de álbum girando em 3D no eixo
vertical (fundo preto, perspectiva leve, sombreamento por ângulo)
e coloca na timeline como clipe normal, pronto pra receber efeitos.

## v0.2.0 (numeração recomeçada, decisão do Victor)

- Capa 3D com profundidade de verdade: caixa com frente, verso,
  lombada e laterais com espessura, e loop perfeito (voltas
  inteiras, o fim emenda no início em qualquer duração).
- Sem cena padrão vaporwave: preview vazio mostra só
  "cybergrunge video" centralizado; sem NOISE no topo.
- Ícones do rail com nome, efeitos em lista organizada por
  categoria com busca, botão de apagar efeito dentro da linha.
- Ctrl+scroll (e Ctrl +/-/0) dá zoom na interface.

## v0.31.0

- Cada efeito com ajustes próprios (velocidade/variação, tamanho/
  detalhe, mistura) além da intensidade.
- Camadas sobrepostas V2/V3 com os modos de mesclagem estilo
  Photoshop (normal, dissolver, escurecer, multiplicar, sobrepor,
  subexpor/sobreexpor, tela, luz direta, matiz, saturação...) e
  trilha de áudio extra A2 mixada.
- Barra de menus com dropdown (Arquivo/Editar/Exibir/Efeitos/Ajuda)
  e painel de Ferramentas (selecionar, cortar, crop, texto,
  mover/transformar, congelar frame com duração escolhida).
- Keyframes de escala/posição/opacidade e rastrear movimento
  (template matching gerando keyframes).
- Ajuste de áudio por clipe: EQ 3 bandas, compressor, tirar
  ruído e normalizar. Crop livre por bordas.
