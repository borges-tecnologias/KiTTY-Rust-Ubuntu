# CLAUDE.md

Instruções para o Claude Code neste projeto. Leia também `ARQUITETURA.md`.

## Projeto

Cliente SSH/Telnet/Raw/serial em Rust com egui. Windows é a plataforma principal; a versão para Linux (Ubuntu 26.04) já compila e instala por `.deb`, mas ainda faltam recursos.

O dono do projeto é o Israel. Responda, comente o código e escreva os textos em português do Brasil.

## Comandos

```bash
cargo check                    # verificação rápida
cargo test                     # 21 testes; o do cofre só roda com --ignored
cargo build --release          # binário em target/release/kitty
KITTY_DATA=/tmp/teste cargo run --release   # não toca nos dados reais
./empacotar-deb.sh             # compila e gera kitty-rust_<versão>_amd64.deb
```

- Rust 1.95 ou mais novo. Use o rustup se o pacote do Ubuntu for mais antigo.
- Pacotes para compilar: `build-essential pkg-config libfontconfig-dev`. Lista testada no Ubuntu 24.04 e no 26.04.
- Para rodar: X11 ou XWayland, `libxkbcommon-x11-0` e OpenGL (`libgl1-mesa-dri`). O `.deb` já declara tudo; biblioteca nova aberta só na execução precisa entrar à mão em `empacotar-deb.sh`.
- A pasta `target` pode passar de 3 GB. Com o disco cheio, use `CARGO_TARGET_DIR` em outro lugar, como `/tmp`.
- `KITTY_DATA` troca a pasta de dados. Sempre use nos testes.
- `KITTY_PICK=/caminho` responde no lugar da janela de arquivo fora do Windows, para os testes.

## Regras do código

- **Todo texto visível usa os dois idiomas:** `t("Português", "English")` ou `tf("… {}", "… {}", valor)`. Nunca escreva texto solto na interface.
- **Cores e fontes vêm de `theme::c()`.** Confira toda tela nova no escuro e no claro. O âmbar é só para a ação principal e o foco.
- Reaproveite `ui/widgets.rs` (`primary`, `button`, `field`, `row`, `toggle`, `dialog`).
- **Nunca bloqueie a linha da interface.** Rede e disco lento vão para o Tokio ou outra linha; volte por `FromConn` e `request_repaint`.
- Segure o `Mutex` do `Emulator` pelo menor tempo possível, e nunca atravesse um `.await` com ele.
- Código de um sistema só fica em `win.rs`, `secret.rs`, `import.rs`, `update.rs`, `conn/x11.rs` e `try_agent` (`conn/ssh.rs`), sempre com a versão dos outros sistemas no `cfg(not(windows))`. Não quebre o Windows ao mexer no Linux.
- Campo novo em `Session` ou `Settings` precisa de valor padrão, para abrir os arquivos já salvos.
- Mudou algo que o usuário percebe? Atualize o `CHANGELOG.md`.

## Armadilhas já encontradas

- `egui-winit` precisa da opção `clipboard`. Sem ela tudo compila, mas Ctrl+V não vê a área de transferência do sistema.
- O egui entrega Ctrl+C e Ctrl+V como `Event::Copy` e `Event::Paste`, mas Ctrl+Shift+C e Ctrl+Shift+V como teclas comuns. `ui/terminal.rs` trata os dois casos.
- `consume_shortcut` aceita Shift a mais: Ctrl+Shift+F3 contaria como Ctrl+F3. Use a função `hit` de `shortcuts()`, que exige a combinação exata.
- Em um campo de texto, leia `lost_focus()` antes de chamar `request_focus()`; na ordem inversa, o Enter para de funcionar.
- Os teclados brasileiros usam AltGr para `/`, `?` e outros. `encode_text` só trata Alt como Meta em letras, números, `.` e `_`.
- No X11, `with_app_id` não tem efeito: o `WM_CLASS` é o nome do executável. Rodando de `target/release` ele é `kitty`; instalado, `kitty-rust`.
- `xdotool key ctrl+F3` pode mandar um Alt a mais no Xvfb, e o atalho parece quebrado. Use os códigos das teclas: `xdotool key 37+69`.
- A API síncrona do `secret-service` precisa da opção `rt-default`. Com `rt-tokio` compila, mas toda chamada falha com `Unsupported`.
- Teste o cofre em um D-Bus isolado (`dbus-run-session`, com `HOME`, `XDG_DATA_HOME`, `XDG_RUNTIME_DIR` e `DISPLAY` próprios e `gnome-keyring-daemon --unlock --components=secrets`), para não mexer nas senhas reais.
- O GNOME não minimiza uma janela que já tem `_NET_WM_STATE_SKIP_TASKBAR`. Minimize primeiro e tire da barra depois.
- Para testar bandeja, transparência e janelas de arquivo sem mexer na tela real, use `gnome-shell --headless --unsafe-mode --virtual-monitor 1280x800` em um `dbus-run-session` com `HOME` e `XDG_RUNTIME_DIR` próprios. Lá o `xdotool` pede autorização: envie teclas e cliques por `org.gnome.Shell.Eval`, com um dispositivo virtual do Clutter.
- O pedido de X11 vai antes do pedido de terminal, e as respostas do servidor chegam na mesma ordem. Em `ssh::run`, a primeira `Failure` é a recusa do X11 e só avisa; a seguinte é do terminal e encerra.
- Para testar o X11, use um `Xvfb -auth` com código próprio e um `sshd` local com `X11Forwarding yes` e `SetEnv XAUTHORITY=<pasta temporária>`; sem isso, o `xauth` do servidor grava no `~/.Xauthority` real.
- Servidor com `X11Forwarding yes` e `xauth` que mesmo assim recusa o X11: veja se o IPv6 está desligado nele. O registro do `sshd` mostra `Failed to allocate internet-domain X11 display socket`, e `AddressFamily inet` na configuração do `sshd` resolve (visto no Debian 12, OpenSSH 9.2).
- Cada aba tem uma cópia da sessão. "Reiniciar sessão" só traz do editor a opção `x11_forwarding`; as outras mudanças valem ao abrir uma aba nova.
- `update.rs` só oferece **Atualizar** ao programa instalado em `/usr/bin/kitty-rust`; rodando de `target`, mostra o link. Para testar, ponha um `curl` e um `pkexec` falsos no começo do `PATH`, em uma cópia do sistema (`overlay` com `chroot`).
- Se a conexão cair dentro do htop ou do vim, `Emulator::notice` restaura a tela normal.

## Segurança: não afrouxe

- Não grave senha sem cifra, nem como solução provisória. Sem cofre, não grave.
- Não escreva senhas em registros, mensagens ou testes.
- Não aceite automaticamente a identidade do servidor, principalmente quando ela mudou.
- Não ligue algoritmos antigos por padrão.
- Nunca mande ao servidor o código verdadeiro do Xauthority, nem ligue o encaminhamento X11 por padrão.
- Não instale atualização sem conferir o SHA-256 na cópia do administrador.
- Mantenha `safe_name`, `encode_paste` e a restrição a `http`/`https` nos links.

## Tarefa: versão para Linux

O programa já compilou e rodou no Ubuntu 24.04 (X11): SSH, Telnet, serial simulada, SFTP, túneis, proxy e ssh-agent funcionaram. No Ubuntu 26.04.1 foram conferidos SSH com chave e com senha, favorito com senha, digitação, redimensionamento, lista e envio de arquivos (SFTP), roteiro local, registro, campainha, bandeja, transparência, reconexão e encaminhamento X11 (`xclock`); o resto do roteiro abaixo ainda não foi repetido nele.

Itens 1, 2, 3, 4 e 6 feitos. O que falta, em ordem de importância:

1. **Compilar e abrir** no Ubuntu 26: feito, sem mudar o código nem a lista de pacotes.
2. **Guardar senhas** (`secret.rs`): feito, com o Secret Service (crate `secret-service`). Testado com o GNOME Keyring; falta o KWallet.
3. **Janelas de arquivo** (`win::pick`): feito, com o `rfd` pelo portal do sistema, sem a opção `wayland`.
4. **Instalação:** feito, com `empacotar-deb.sh` e `assets/linux`. Não troque o nome `kitty-rust` por `kitty`: já existe um terminal famoso com esse comando, e o ícone na barra depende do nome do executável.
5. **Fontes do terminal:** `terminal_fonts` em `theme.rs` só procura na pasta do Windows. No Linux aparece apenas a JetBrains Mono embutida.
6. **Bandeja, transparência e som** (`win.rs`): feito e testado no GNOME 50. Falta o KDE.
7. **Wayland nativo:** hoje roda pelo XWayland. Bandeja, transparência e campainha de `win.rs` dependem do X11 e precisariam de outra solução. Ligar a opção `wayland` do `eframe` exige testar arrastar, redimensionar, sempre visível e área de transferência.

Porta serial no Linux: o usuário precisa estar no grupo `dialout`.

## Como lançar uma versão

1. Suba `version` em `Cargo.toml` e `Cargo.lock` e feche a seção no `CHANGELOG.md`.
2. Rode os testes e `./empacotar-deb.sh`.
3. Envie o commit e publique uma Release com a tag `vX.Y.Z` e o `kitty-rust_X.Y.Z_amd64.deb`, sem mudar o nome. O GitHub junta o código-fonte sozinho.

Sem a Release, ninguém é avisado. Rascunho e pré-lançamento não contam.

## Como testar

Rode `cargo test` e depois teste de verdade, com um servidor SSH local em porta alta e `KITTY_DATA` temporário. Para mudanças visuais, tire capturas da tela; sem monitor, use `xvfb-run` com um gerenciador de janelas simples (openbox) e `xdotool`.

Roteiro mínimo antes de entregar:

- conectar com senha errada e depois com a certa
- salvar favorito, fechar o programa, abrir e conectar por ele
- copiar e colar pelo teclado; colar várias linhas
- abrir o htop, redimensionar a janela e sair
- derrubar o servidor e ver a reconexão
- enviar e baixar um arquivo com acento no nome
- trocar idioma e tema

Ainda sem teste em nenhum sistema: porta serial física, proxy com usuário e senha corretos, Pageant e `compilar.bat`.
