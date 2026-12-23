# cybergrunge video

Editor de vídeo simplificado estilo CapCut/Clipchamp, em Rust (egui),
com a pilha de efeitos do cybergrunge inteira — e os que só existem
em vídeo. FFmpeg por baixo pra ler e exportar qualquer formato.

**Versão atual: Cozygrade: 0.40.07** — novidades em
[RELEASE_NOTES.md](RELEASE_NOTES.md).

## Rodar

Windows: roda o `CybergrungeVideo-Setup-v0.40.07.exe`. O instalador
pede administrador (UAC) no começo, então dá pra instalar em
Program Files ou em outro disco sem configurar nada na mão. O app
em si roda como usuário comum — não marca "executar como
administrador" nele (isso quebra arrastar arquivo do Explorer);
preferências, autosave e o FFmpeg baixado ficam em
`%LOCALAPPDATA%\cybergrunge-video`, e o atualizador pede UAC
sozinho na hora de trocar o .exe.
Sem janela de terminal — é só o app. Se faltar o FFmpeg, o app
mostra um botão **Baixar FFmpeg agora** (baixa uma vez pra pasta do
app). Se você já tem FFmpeg no PATH, ele usa esse.

Compilar do código: `cargo build --release` (precisa da pasta `src/`
inteira junto do `Cargo.toml`; gera o app e o
`cybergrunge-video-updater`).

## Atualização automática

Ao abrir, o app verifica a versão no GitHub
(github.com/victorikarocommits/cybergrunge-video) e, se tiver versão
nova, mostra o diálogo de atualização com as novidades. Atualizar
fecha o app e o atualizador baixa o código novo, recompila com o
cargo (cache persistente, rápido da segunda vez em diante), troca o
`.exe` (o antigo fica como `.exe.bak`) e reabre já atualizado.
Precisa do Rust instalado (rustup.rs) pra recompilar; sem ele, o
app antigo continua funcionando. Clicar no retângulo com o nome da
versão na barra de cima verifica na hora.

Cada atualização tem **nome + número** (estilo Hydra Launcher):
funcionalidade nova ganha nome novo pelo tema (Eyesync, Violetcut);
correção na mesma linha mantém o nome (0.37.01, 0.37.02...).

## Importar — tudo

Arrasta pra janela ou pra timeline, importa pelo menu/rail ou cola
com **Ctrl+V** (imagem da área de transferência ou caminho de
arquivo):

- **Vídeo**: mp4, mkv, mov, webm, avi, wmv, flv, m4v, mpg, ts, 3gp, ogv…
- **Imagem**: jpg, png, webp, bmp, tiff, tga, avif, heic, psd, exr, svg…
  (entra com 5s, estica até 60s no corte)
- **GIF**: anima em loop pelo tempo que você deixar na timeline
- **Áudio/música**: mp3, wav, ogg, flac, m4a, aac, opus, wma, aiff…
  (vira visualizer — 12 estilos, do Círculo Trap Nation ao
  Equalizador; troca na listinha do painel do clipe)

## Formatos

16:9 YouTube, 9:16 Reels/TikTok, **Spotify Canvas 1080×1920**,
1:1 quadrado e 4:5 feed — troca no seletor da barra da timeline,
perto do ajustar.

## Timeline e trilhas

Trilhas **V3/V2/V1** (camadas sobrepostas com 27 modos de
mesclagem estilo Photoshop e preview no hover) e **A1/A2/A3**
(todas tocam na prévia e mixam na exportação). Altura de cada
trilha ajustável arrastando a borda no cabeçalho.

- **S** lâmina de corte estilo FL Studio (cursor vira a lâmina,
  clica e corta ali; arrastar corta vários); **Shift+S** corta no
  playhead; **Esc/V** volta pra selecionar
- **Ctrl+arrastar** seleciona vários clipes; **Ctrl+G** agrupa
  (efeito num membro vale pra todos); **Ctrl+T** transforma a mídia
- Botão direito no clipe: desvincular áudio, mover de trilha,
  mutar, duplicar, congelar frame, apagar
- Arrasta clipe pra reordenar/trocar de trilha; bordas cortam com
  ímã inteligente (playhead, zero, bordas dos outros)
- **Espaço** play, **J/K/L** ré/pausa/play, **Delete** apaga,
  **Ctrl+Z** desfaz, **←/→** anda 1s (Shift = 5s), **LOOP** repete
- Velocidade 0,1x–8x com a duração mudando na timeline, volume,
  mute por clipe, fade in/out, transição de entrada, crop livre,
  keyframes, rastrear movimento, girar, espelhar, reverso, máscara
  retângulo/círculo com borda suave
- Beat sync: detectar batidas do clipe da música, BPM, marcadores
  na timeline, cortar nas batidas e preset que pulsa no beat
- Texto/legenda com cor, fundo e animação; ajustes de cor completos
  (exposição, contraste, saturação, temperatura, recoloração com
  círculo de cores...); EQ/compressor/denoise/normalizar por clipe

Painel direito recolhe sozinho sem clipe selecionado (a prévia
ganha largura). Zoom da interface com **Ctrl+scroll** — zoom, tema
e cor de destaque ficam salvos entre aberturas.

## Efeitos (pilha reordenável)

107 tipos de efeito em Distorção, Só vídeo, Cor e ajustes e
Textura grunge — granulado, CRT, VHS jitter, limiar e xerox fixos
(sem pulsar), datamosh, pixel sort, eco, feedback, dithering,
ASCII, chroma key de verdade, **Max Headroom** e **Gross Beat
(tempo)** com 30 presets de corte seco. Cada efeito tem intensidade,
ajustes próprios e **mesclagem dentro do efeito** com preview no
hover. A ordem da pilha é a ordem real de processamento.

Presets de 1 clique (VHS Quebrado, CRT Arcade, Game Boy, Ácido
Total, 8 presets com Gross Beat...), aleatório e **preset teu**
salvo com nome.

## GERAR

Capa 3D (frente, verso e lombada girando em 3D, loop perfeito),
fundo animado, contagem regressiva, texto animado e visualizer da
música — tudo vira clipe normal na timeline.

## Exportar

MP4 (H.264+AAC, encoder GPU NVENC/AMF/QSV quando tem), WebM
(VP9+Opus), GIF animado ou MP3. 720p/1080p, 30/60 fps, qualidade
alta/normal/leve — e fila pra exportar 9:16 + 1:1 + Spotify Canvas
de uma vez. Projeto salva/abre em **.cgv**, com autosave a cada
60s e histórico das últimas 10 versões.

Linha de comando: `cybergrunge-video --render projeto.cgv saida.mp4`
exporta sem abrir a janela; `--probe arquivo` mostra o que o
FFmpeg achou do arquivo.

## Temas e identidade

Manual Purple Cybergrunge: preto violeta, roxo elétrico só em
seleção/ação principal, componentes retos sem borda arredondada,
barra de cima estilo Illustrator com o nome da versão. Temas: 3
roxos (escuro, profundo, claro lavanda), claro, preto puro, verde
terminal e azul noite.

## Versionamento

Numeração espaçada: funcionalidade nova sobe o meio
(0.36.0 → 0.37.0) e ganha nome novo pelo tema; correção sobe o fim
(0.37.01, 0.37.02...) mantendo o nome; 1.0.0 só na super mega
atualização. Histórico em [RELEASE_NOTES.md](RELEASE_NOTES.md).

## Créditos

Ícones da interface: [Lucide](https://lucide.dev), licença ISC.
