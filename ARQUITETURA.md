# Arquitetura

## Visão geral

O programa é um único executável. A interface roda na linha principal; cada aba tem uma tarefa de rede própria no Tokio.

```
 Interface (egui, linha principal)              Rede (Tokio, 3 linhas)
┌──────────────────────────────────┐          ┌──────────────────────────────┐
│ App ─ telas, atalhos, diálogos   │  ToConn  │ conn::start                  │
│  └─ Tab (uma por aba) ───────────┼─────────►│  ├─ ssh.rs    + túneis, SFTP │
│       ▲                          │          │  ├─ plain.rs  Telnet e Raw   │
│       │ FromConn                 │          │  └─ serial.rs                │
│       └──────────────────────────┼──────────┤        │ Link::feed          │
│                                  │          └────────┼─────────────────────┘
│ ui/terminal.rs desenha ◄── Arc<Mutex<Emulator>> ◄────┘
└──────────────────────────────────┘
```

**Por que o emulador é alimentado pela rede, e não pela interface:** o egui não redesenha uma janela minimizada. Se a interface processasse os dados, uma sessão minimizada pararia de responder e cairia. Assim, a rede nunca espera a tela.

## Caminho dos dados

**Do servidor para a tela**
1. A tarefa da conexão lê bytes e chama `Link::feed`.
2. `Emulator::feed` converte a codificação, grava o registro, atualiza a grade e avança o roteiro de login.
3. Respostas do próprio terminal (posição do cursor, por exemplo) voltam direto ao servidor.
4. `request_repaint` acorda a interface, que trava o emulador só durante o desenho.

**Do teclado para o servidor**
1. `ui/terminal.rs` traduz teclas em bytes com `ui/keys.rs`.
2. `Tab::send` coloca em um canal `ToConn`: `Text` (será codificado) ou `Data` (bytes prontos).

**Perguntas durante a conexão** (senha, identidade do servidor): a tarefa envia `FromConn::Prompt` ou `FromConn::HostKey` com um canal `oneshot` dentro e espera. O diálogo responde por ele. Se a aba fechar, o canal cai e a conexão termina.

## Módulos

| Arquivo | Responsabilidade |
|---|---|
| `main.rs` | Abre a janela |
| `cli.rs` | Opções da linha de comando |
| `app.rs` | Estado geral, abas, atalhos, barra inferior, favoritos |
| `tab.rs` | Uma aba: sessão, emulador, estado da conexão, reconexão, arquivos |
| `term.rs` | Emulador (`alacritty_terminal`), codificações, registro, roteiro de login |
| `config.rs` | Estruturas salvas e leitura/gravação dos JSON |
| `secret.rs` | Guardar e abrir senhas (DPAPI no Windows, Secret Service no Linux) |
| `import.rs` | Sessões do KiTTY e do PuTTY |
| `i18n.rs` | Idioma |
| `theme.rs` | Cores, fontes, estilo, paletas do terminal |
| `win.rs` | Recursos do sistema: bandeja, transparência, som, janelas de arquivo |
| `logo.rs`, `icons.rs` | Marca e ícones Phosphor |
| `update.rs` | Atualização pela última Release do GitHub |
| `conn/mod.rs` | Mensagens, `Link`, automação, textos de erro |
| `conn/ssh.rs` | SSH: chave do servidor, autenticação, túneis |
| `conn/x11.rs` | Encaminhamento X11 (Linux): liga os programas gráficos do servidor à tela local |
| `conn/plain.rs` | Telnet (negociação) e Raw |
| `conn/serial.rs` | Porta serial |
| `conn/proxy.rs` | Cliente SOCKS5/HTTP e servidor SOCKS5 dos túneis dinâmicos |
| `conn/sftp.rs` | Arquivos |
| `ui/terminal.rs` | Desenho da grade, seleção, mouse, rolagem, links |
| `ui/keys.rs` | Teclas, mouse e colagem em bytes |
| `ui/titlebar.rs` | Barra de título, abas e menu da aba |
| `ui/sidebar.rs` | Lista de sessões |
| `ui/home.rs` | Tela inicial |
| `ui/editor.rs` | Criar e editar sessão |
| `ui/settings.rs` | Configurações |
| `ui/files.rs` | Painel de arquivos |
| `ui/dialogs.rs` | Senha, identidade, confirmações, gerar chave |
| `ui/widgets.rs` | Botões, campos, chaves, linhas de configuração |

## Pacote para Linux

`empacotar-deb.sh` compila e monta o `.deb` só com ferramentas do próprio Ubuntu (`dpkg-dev`). O atalho e o ícone ficam em `assets/linux`; o ícone é o quadro de 256 px de `assets/kitty.ico`.

- **Dependências:** `dpkg-shlibdeps` calcula as bibliotecas ligadas ao executável. As de janela, teclado, fontes e OpenGL são abertas só na execução e estão listadas à mão no script.
- **Nome da janela:** no X11, o `with_app_id` do `main.rs` não tem efeito; o `WM_CLASS` vem do nome do executável. Instalado como `kitty-rust`, ele combina com o `StartupWMClass` do atalho.

## Decisões

**Idiomas no próprio lugar.** Cada texto é escrito como `t("Salvar", "Save")`. Não há arquivo de tradução, então não existe tradução faltando, e a troca vale no quadro seguinte. O custo: um terceiro idioma exigiria mudar todas as chamadas.

**Desenho do terminal.** A largura da célula é arredondada para pixels inteiros. Trechos ASCII do mesmo estilo saem juntos; o resto vai caractere a caractere, na posição exata. Linhas de caixa (`┌─┐`, `█`) são desenhadas como retângulos, para não deixar frestas. Ligaduras são quebradas de propósito: em um terminal, `!=` precisa aparecer como foi digitado.

**Janela sem moldura do sistema.** As abas ficam na barra de título. Arrastar e redimensionar são pedidos ao sistema por `ViewportCommand`.

**Bandeja própria.** Usa `Shell_NotifyIconW` diretamente. A biblioteca `tray-icon` descartava cliques quando o sistema não informava a posição do ícone, e a janela podia não voltar.

**Bandeja no Linux.** Usa o protocolo StatusNotifierItem (crate `ksni`). A janela é minimizada e sai da barra, em vez de ser desmontada, e assim volta no mesmo lugar e tamanho. Se a bandeja sumir, a janela volta sozinha.

**Janelas de arquivo.** `win::pick` recebe o que fazer com a escolha, em vez de devolver o caminho. No Linux a janela é de outro programa, e esperar por ela congelaria a tela; a espera fica em outra linha, e `App::logic` aplica a escolha no quadro seguinte. No Windows, a janela continua abrindo na linha da interface.

**X11 no Linux.** Transparência, campainha e bandeja usam uma conexão X11 própria e curta (`x11rb`), que também vale no XWayland.

**Reconexão.** Só acontece se a sessão chegou a conectar e terminou com erro (`Fail.error`). `exit`, cancelar a senha e recusar a identidade não reconectam.

## Segurança

- Identidade do servidor: gravada na primeira conexão. Se mudar, o diálogo avisa, e aceitar aparece em vermelho, sem botão em destaque.
- Algoritmos fracos (SHA-1, CBC, 3DES, `ssh-rsa`) ficam desligados e só entram com `legacy_algorithms`, por sessão.
- Senhas nunca vão para o JSON em texto puro. No Windows ele guarda a senha cifrada; no Linux, só `cofre:<id>`, e a senha fica no cofre do sistema. Sem cofre, ou com ele trancado, `secret::seal` devolve vazio, nada é gravado e o programa avisa.
- No Linux, `App::sweep_passwords` apaga do cofre as senhas que nem o arquivo, nem as abas, nem o editor usam mais. Roda depois de salvar as sessões e ao sair. Uma sessão duplicada divide o mesmo identificador com a original, por isso a exclusão nunca é direta.
- As chamadas ao cofre rodam em outra linha, com prazo de 3 segundos. O pedido de desbloqueio não segura a tela.
- Encaminhamento X11 (`x11_forwarding`): desligado por padrão, por sessão. O servidor recebe um código falso, sorteado a cada conexão; `x11::relay` confere esse código e só então o troca pelo verdadeiro, lido do Xauthority. Canal X11 sem a opção ligada é recusado. O acesso à tela é completo, como no `ssh -X` do Ubuntu (o XWayland não oferece a extensão `SECURITY`, que permitiria restringir), por isso o aviso no editor.
- Atualização (`update.rs`): consulta e download só por HTTPS, com o `curl`. O instalador precisa ter o nome exato da versão, vir das Releases deste repositório e ter `digest` SHA-256. O `pkexec` roda um roteiro que copia o arquivo para uma pasta do administrador, confere essa cópia e só então chama o `apt-get`. O SHA-256 vem do mesmo GitHub: protege contra arquivo corrompido ou trocado no caminho, não contra a conta invadida.
- O servidor pode escrever na área de transferência (OSC 52), com aviso, mas nunca ler.
- Nome de arquivo vindo do servidor passa por `sftp::safe_name` antes de ir para o disco.
- Texto colado perde os caracteres de controle, para não escapar do modo de colagem protegida.
- Links só abrem com `http://` ou `https://`.

## Dados salvos

JSON gravado em arquivo temporário e renomeado. Se um arquivo estiver corrompido, uma cópia `.corrompido-<hora>` é guardada antes de seguir com o padrão. Campos novos precisam de valor padrão (`#[serde(default)]`), para abrir os arquivos antigos.
