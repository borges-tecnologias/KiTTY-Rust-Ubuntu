# Histórico de mudanças

O formato segue o [Keep a Changelog](https://keepachangelog.com/pt-BR/1.1.0/) e as versões seguem o [Versionamento Semântico](https://semver.org/lang/pt-BR/).

## [Não lançado]

### Planejado
- Completar a versão para Linux: fontes do sistema no terminal e Wayland nativo. Detalhes em `CLAUDE.md`.

## [1.1.0] - 2026-12-29

### Adicionado
- Atualização pelo próprio programa, no Ubuntu: **Atualizar** baixa o `.deb` da última Release, confere o SHA-256 informado pelo GitHub, instala com a senha de administrador e reabre o programa. Com conexões abertas, ele não reabre sozinho: mostra **Reabrir agora**
- Página Atualização em Configurações, com **Verificar atualizações**, que mostra a versão instalada e a do GitHub
- Verificação ao abrir, com uma faixa na página inicial quando há versão nova

### Alterado
- O pacote passa a depender de `curl` e `pkexec`

## [1.0.0 para Linux] - 2026-12-28

Primeira versão publicada em Releases, com o pacote para o Ubuntu 26.04.

### Adicionado
- Pacote `.deb` para o Ubuntu 26.04, com atalho no menu e ícone. O comando instalado é `kitty-rust`
- `empacotar-deb.sh`, que compila e gera o pacote
- Senhas guardadas no Linux, no cofre do sistema (GNOME Keyring, KWallet)
- Janelas de escolher e salvar arquivo no Linux: enviar arquivos, procurar chave e registro, roteiro local, salvar a chave gerada, pasta de downloads e importação da pasta portátil
- Bandeja, transparência da janela e som da campainha no Linux
- Encaminhamento X11 nas sessões SSH no Linux, como o `ssh -X`: opção por sessão em Túneis, desligada por padrão. Se o servidor recusar ou não houver tela, o terminal avisa e a conexão continua

### Alterado
- No Linux e no macOS, a chave privada gerada é gravada só para o dono (modo 600), como o `ssh` exige
- `LICENSE` no formato padrão da licença MIT, com o autor deste programa e o crédito ao KiTTY

### Corrigido
- Se a senha nova não pudesse ser guardada, a antiga era apagada sem aviso. Agora a antiga fica, e o editor continua aberto com um aviso
- Se a chave gerada não pudesse ser gravada, ela era perdida. Agora continua na tela para tentar em outra pasta
- "Reiniciar sessão" ignorava a opção de encaminhamento X11 mudada no editor com a aba aberta, e reconectava com a escolha antiga

### Verificado
- Compila e roda no Ubuntu 26.04.1 com o Rust 1.100

## [1.0.0] - 2026-12-23

Primeira versão, reescrita em Rust a partir das ideias do KiTTY 0.76. Foi compilada duas vezes no mesmo dia; a segunda, atual, inclui os itens marcados com (2).

### Adicionado
- SSH 2, Telnet, Raw e serial, em abas
- Interface nova, em português do Brasil e inglês, com temas escuro e claro
- Sessões em pastas, com cor, busca e anotações
- **Salvar Favorito** no menu da aba, com usuário e senha (2)
- Menu da aba: editar, duplicar, reiniciar e fechar (2)
- Senhas cifradas pelo Windows (DPAPI)
- Chaves OpenSSH e `.ppk`, Pageant, agente do Windows e gerador de chaves
- Conferência da identidade do servidor
- Túneis locais, remotos e dinâmicos; proxy SOCKS5 e HTTP
- Painel de arquivos (SFTP)
- Comandos ao conectar, roteiro de login, comandos rápidos, anti-ociosidade
- Reconexão automática
- Importação de sessões do KiTTY e do PuTTY
- Bandeja, transparência, sempre visível, enrolar janela, tela cheia e proteção do teclado
- Codificações UTF-8, Windows-1252 e CP850

### Corrigido (2)
- Ctrl+V, Ctrl+Shift+V e Ctrl+Shift+C não funcionavam com textos de outros programas
- Ctrl+Shift+F2, F3 e outros, usados pelos comandos rápidos, acionavam o atalho sem Shift
- A janela podia não voltar da bandeja
- O terminal perdia o teclado depois de fechar um menu ou desenrolar a janela
- O campo de senha perdia o teclado ao clicar fora dele

### Removido em relação ao KiTTY 0.76
- SSH-1, Rlogin, SUPDUP, ZModem, GSSAPI, impressão, imagem de fundo, ADB, Cygwin, editor, chat e as ferramentas separadas
