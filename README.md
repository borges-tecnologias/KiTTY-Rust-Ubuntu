# KiTTY em Rust

Cliente SSH, Telnet, TCP puro (Raw) e serial, em português do Brasil e inglês, com temas escuro e claro. Reescrita independente inspirada no KiTTY 0.76, de Cyril Dupont, que nasceu do PuTTY, de Simon Tatham. Não é uma versão oficial de nenhum dos dois.

- **Windows 10 e 11 (64 bits):** plataforma principal. Abra `kitty.exe`; não precisa instalar.
- **Ubuntu 26.04 (64 bits):** instala por pacote `.deb`, em [Releases](https://github.com/borges-tecnologias/KiTTY-Rust-Ubuntu/releases/latest). Veja o que muda em [Linux](#linux).

## O que ele faz

- Abas, sessões salvas em pastas, com cor, busca e anotações
- **Salvar Favorito:** botão direito na aba guarda o servidor, o usuário e a senha
- Senha, teclado interativo, chaves OpenSSH e `.ppk`, Pageant e agente do Windows
- Conferência da identidade do servidor, com aviso quando ela muda
- Painel de arquivos (SFTP) para enviar e baixar
- Túneis locais, remotos e dinâmicos (SOCKS5); conexão por proxy SOCKS5 ou HTTP
- Atualização pelo próprio programa no Ubuntu, em Configurações › Atualização
- Janelas gráficas do servidor na sua tela (encaminhamento X11, como o `ssh -X`), só no Linux. Ligue por sessão, em Túneis, e apenas em servidores confiáveis: quem controla o servidor pode ver a tela e o teclado de outros programas X11 abertos. O servidor precisa de `X11Forwarding yes` e do `xauth` instalado
- Comandos ao conectar, roteiro de login, comandos rápidos, anti-ociosidade
- Reconexão automática quando a conexão cai
- Registro da sessão em arquivo, codificações UTF-8, Windows-1252 e CP850
- Importação de sessões do KiTTY e do PuTTY (as senhas não vêm junto)

## Primeiros passos

1. Digite `usuario@servidor` na tela inicial e clique em **Conectar**.
2. Na primeira vez, confira a impressão digital do servidor.
3. Para guardar, clique com o botão direito na aba e escolha **Salvar Favorito**.

**Idioma e tema:** engrenagem no alto, à direita > **Aparência e idioma**.

**MikroTik ou switch antigo que recusa a conexão:** edite a sessão e ligue **Aceitar algoritmos antigos** em **Autenticação**.

## Onde ficam os dados

| Situação | Pasta |
|---|---|
| Windows | `%APPDATA%\KiTTY-Rust` |
| Linux | `~/.config/KiTTY-Rust` |
| Portátil | pasta `dados` ao lado do executável, se ela existir |

Arquivos: `configuracoes.json`, `sessoes.json` e `servidores-conhecidos.json`.

No Windows, as senhas são cifradas pelo próprio sistema (DPAPI) e só abrem na mesma conta, no mesmo computador. Uma cópia de `sessoes.json` levada para outra máquina mantém as sessões, mas pede as senhas de novo.

No Linux, elas ficam no cofre de senhas do sistema (GNOME Keyring, KWallet ou outro compatível com o Secret Service), e `sessoes.json` guarda só um identificador. Se o cofre estiver trancado, o sistema pede a senha dele. Excluir a sessão ou remover a senha também a apaga do cofre.

Atenção: respostas do **roteiro de login** ficam sem cifra.

## Atalhos

| Ação | Teclas |
|---|---|
| Nova conexão / nova sessão salva | Ctrl+Shift+T / Ctrl+Shift+N |
| Fechar aba / reiniciar sessão | Ctrl+Shift+W / Ctrl+Shift+R |
| Próxima aba / anterior | Ctrl+Tab / Ctrl+Shift+Tab |
| Copiar / colar | Ctrl+Shift+C / Ctrl+Shift+V |
| Aumentar / diminuir / restaurar fonte | Ctrl+= / Ctrl+- / Ctrl+0 |
| Rolar o histórico | Shift+Page Up / Shift+Page Down |
| Abrir link | Ctrl+clique |
| Menu do terminal | Ctrl+botão direito |
| Executar roteiro local | Ctrl+F2 |
| Arquivos do servidor | Ctrl+F3 |
| Registrar em arquivo | Shift+F5 |
| Enviar para a bandeja | Ctrl+F6 |
| Sempre visível | Ctrl+F7 |
| Escrever comando | Ctrl+F8 |
| Proteger o teclado | Ctrl+F9 |
| Enrolar a janela | Ctrl+F12 |
| Mostrar ou esconder sessões | Ctrl+Shift+B |
| Configurações | Ctrl+, |
| Tela cheia | Alt+Enter |
| Comandos rápidos | Ctrl+Shift+F1 a F12, à sua escolha |

## Linha de comando

    kitty.exe -load "Nome da sessão"
    kitty.exe usuario@servidor -P 2222 -i C:\chaves\id_ed25519
    kitty.exe -telnet 192.168.0.2

No Linux instalado pelo pacote, o comando é `kitty-rust`, com as mesmas opções.

| Opção | Efeito |
|---|---|
| `-load NOME` | abre uma sessão salva (pode repetir) |
| `-ssh` `-telnet` `-raw` `-serial` | protocolo |
| `-P PORTA` | porta |
| `-l USUARIO` | usuário |
| `-i ARQUIVO` | chave privada |
| `-cmd TEXTO` | comando ao conectar (`\n` separa linhas) |
| `-pw SENHA` | senha; fica visível para outros programas do computador, prefira o favorito |

## Instalar no Ubuntu 26.04

Baixe o `.deb` em [Releases](https://github.com/borges-tecnologias/KiTTY-Rust-Ubuntu/releases/latest) e, na pasta do arquivo:

    sudo apt install ./kitty-rust_*_amd64.deb

Da versão 1.1.0 em diante, o KiTTY consulta o GitHub ao abrir e avisa na página inicial quando há versão nova. **Atualizar** baixa, confere e instala; o sistema pede a senha de administrador. Quem tem a 1.0.0 precisa instalar a 1.1.0 à mão uma vez.

## Compilar

Precisa do Rust 1.95 ou mais novo: https://rustup.rs

**Windows:** dois cliques em `compilar.bat`.

### Linux

Para compilar e gerar o pacote:

    sudo apt install build-essential pkg-config libfontconfig-dev
    ./empacotar-deb.sh

Para instalar, ou reinstalar depois de compilar de novo:

    sudo apt install --reinstall ./kitty-rust_1.1.0_amd64.deb

O programa aparece no menu como **KiTTY Rust** e no terminal como `kitty-rust`. Para remover: `sudo apt remove kitty-rust`; suas sessões continuam em `~/.config/KiTTY-Rust`.

O pacote gerado no Ubuntu 26.04 não instala em versões anteriores, porque exige a glibc 2.43. Nelas, gere o pacote no próprio sistema.

Para só compilar, sem pacote: `cargo build --release`, e o programa fica em `target/release/kitty`. A pasta `target` pode passar de 3 GB; com pouco espaço, aponte `CARGO_TARGET_DIR` para outro disco.

O que muda no Linux:

- **Janelas de arquivo:** são as do próprio sistema (portal XDG, ou `zenity` se ele faltar).
- **Bandeja:** no GNOME, depende da extensão AppIndicators, que já vem ligada no Ubuntu. Sem bandeja, o programa avisa e a janela continua visível.
- **Campainha com som:** usa o som de alerta do sistema. Se ele estiver desligado nas configurações do Ubuntu, não toca.
- **Importar do KiTTY e do PuTTY:** só pela pasta portátil, porque não há registro do Windows.
- **Fonte do terminal:** só a JetBrains Mono, que vem no programa.

Em Wayland, o programa roda pelo XWayland. O nome instalado é `kitty-rust` porque já existe um terminal famoso chamado `kitty` no Linux.

## O que não foi trazido do KiTTY original

SSH-1, Rlogin, SUPDUP, ZModem, encaminhamento X11 no Windows, GSSAPI/Kerberos, impressão, imagem de fundo, integração com ADB e Cygwin, o editor de texto e o servidor de chat escondidos, e as ferramentas separadas (klink, kscp, kageant).

## Mais documentação

- [ARQUITETURA.md](ARQUITETURA.md): como o código está organizado e por quê
- [CHANGELOG.md](CHANGELOG.md): o que mudou
- [CLAUDE.md](CLAUDE.md): instruções para o Claude Code

## Licença

MIT, em `LICENSE`. As licenças das fontes e dos ícones estão em `assets/fonts`.
# KiTTY-Rust-Ubuntu
