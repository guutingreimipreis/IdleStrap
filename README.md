<p align="center">
  <img src="public/idlestrap.png" alt="Logo do IdleStrap" width="96">
</p>

<h1 align="center">IdleStrap</h1>

<p align="center"><strong>Suas contas Roblox, seus jogos e suas sessões em uma só janela.</strong></p>

<p align="center">Windows 10/11 x64 · Rust · TypeScript · Tauri 2</p>

<p align="center">
  <strong><a href="https://github.com/guutingreimipreis/IdleStrap/releases/latest/download/IdleStrapInstaller.exe">⬇ Baixar o instalador para Windows x64</a></strong>
  · <a href="https://github.com/guutingreimipreis/IdleStrap/releases">Ver versões</a>
</p>

<p align="center">
  <a href="#instalação-e-primeiros-passos">Instalação</a> ·
  <a href="#galeria">Galeria</a> ·
  <a href="#como-o-código-funciona">Código</a> ·
  <a href="#últimas-atualizações">Atualizações</a>
</p>

O IdleStrap é um gerenciador de contas e sessões do Roblox para Windows. Abra a tela inicial do Roblox na conta que você escolher, entre com várias contas no mesmo servidor e acompanhe as janelas pelo app. O **Potato Mode** reduz o detalhe gráfico para quem quer manter outras contas abertas com uma configuração mais leve.

![Tela de contas do IdleStrap com contas demonstrativas](docs/images/contas.png)

## O que dá para fazer

| Área | Recursos |
| --- | --- |
| **Contas** | Login em janela isolada, fotos das contas, presença, identificação de conta Principal e atalho para abrir a **Frontpage** do Roblox. |
| **Jogar** | Catálogo com busca pelo nome, entrada por link ou ID, busca de servidores, amigos online, favoritos, histórico e perfis de lançamento. |
| **Sessões** | Fila de abertura, prévia ao vivo, grade de janelas, painel flutuante e atividade com registros de lançamentos, quedas e retomadas. |
| **Automação** | Anti-AFK, reconexão automática e Auto Rejoin periódico para as contas alternativas. |
| **Desempenho** | Ajustes de CPU, memória e tamanho de janela por conta alternativa, Potato Mode por instalação do Roblox e limite de FPS compartilhado. |
| **Personalização** | Dez presets de cor, cores editáveis, densidade ajustável e suporte à preferência de movimento reduzido do Windows. |

## Galeria

| Jogar | Automação |
| --- | --- |
| ![Tela Jogar com opções de catálogo, link, servidores, amigos e histórico](docs/images/jogar.png) | ![Configuração de Anti-AFK, reconexão e Auto Rejoin](docs/images/automacao.png) |
| Escolha o destino antes de iniciar a fila. | Defina o que pode rodar em segundo plano. |

| Aparência | Histórico de atualizações |
| --- | --- |
| ![Configurações de aparência com presets e amostras de cores](docs/images/aparencia.png) | ![Janela Novidades com as cinco últimas versões do IdleStrap](docs/images/novidades.png) |
| Personalize as cores e a densidade da interface. | Abra **Novidades** no rodapé de Configurações para ver as últimas mudanças. |

As capturas usam dados de demonstração.

## Instalação e primeiros passos

1. Clique em **Baixar o instalador para Windows x64** no topo e execute o arquivo `IdleStrapInstaller.exe`. O link baixa o setup anexado à última versão publicada. O instalador usa o Microsoft Edge WebView2 e prepara o componente se ele estiver ausente.
2. Em **Contas → Adicionar conta → Entrar no Roblox**, acesse a página oficial na janela de login do aplicativo.
3. Use **Frontpage** para abrir a tela inicial de uma conta ou selecione as contas e vá em **Jogar** para escolher um destino. Ative **Multi Conta** antes de abrir os clientes quando quiser usar várias instâncias.
4. Em **Sessões**, acompanhe a fila e as janelas. Pressione **Ctrl+Shift+O** para alternar o painel flutuante quando o atalho estiver disponível.

O IdleStrap continua na bandeja do Windows ao fechar a janela. Para sair, use **Sair do IdleStrap** na bandeja. Se a interface abrir em branco, segure **Shift** ao iniciar ou execute `IdleStrap.exe --safe-video` para abrir com a aceleração gráfica da interface desativada.

### Contas, desempenho e privacidade

- **Conta Principal.** O Auto Rejoin periódico e as otimizações por conta alternativa preservam a Principal. A reconexão após queda segue as opções de automação. O Potato Mode e o limite de FPS operam sobre configurações compartilhadas do cliente e podem afetar a Principal.
- **Potato Mode.** Abra **Configurações → Roblox → Potato Mode** com o Roblox fechado. O IdleStrap guarda os valores anteriores para restauração. O efeito visual e o ganho de desempenho variam conforme o cliente, o jogo e o computador. [Lista oficial de FastFlags](https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569)
- **Dados locais.** A sessão fica no cofre local protegido pela DPAPI do usuário do Windows. Os backups usam a mesma proteção. A pasta de dados pode ser aberta em **Configurações → Dados e backup**. [Documentação da DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)
- **Alertas opcionais.** Em **Configurações → Alertas**, configure um webhook do Discord para avisos de queda. O envio da última captura disponível é opcional. A prévia pode ficar indisponível em alguns modos gráficos ou quando a janela está minimizada.

### Um fluxo para jogar com várias contas

1. Marque sua conta de uso diário como **Principal** e configure as secundárias em **Contas**.
2. Com o Roblox fechado, ative **Multi Conta**. Selecione as contas que vão jogar e abra **Jogar**.
3. Escolha um jogo pelo catálogo ou cole o link do servidor. Use **Salvar perfil** para recuperar a seleção de contas e o destino em outra sessão.
4. Acompanhe a entrada pela fila em **Sessões**. Use **Ao vivo** para ver as prévias e **Atividade** para investigar quedas e tentativas de reconexão.

## Como o código funciona

A interface TypeScript roda no WebView2. Ela usa `invoke()` para chamar comandos Rust pela ponte do Tauri. O backend consulta os serviços do Roblox, guarda o estado local e usa APIs do Windows para acompanhar os processos e as janelas.

1. **Login.** [`login.rs`](src-tauri/src/login.rs) abre a página oficial em um perfil temporário isolado. Depois da validação, [`model.rs`](src-tauri/src/model.rs) salva a sessão e as preferências no cofre local.
2. **Destino e lançamento.** [`roblox.rs`](src-tauri/src/roblox.rs) reúne as chamadas de catálogo, presença, servidores e tickets. A interface envia o destino e os IDs das contas para [`commands.rs`](src-tauri/src/commands.rs). [`sessions.rs`](src-tauri/src/sessions.rs) organiza a fila e acompanha a entrada antes de avançar quando possível. [Deep links do Roblox](https://create.roblox.com/docs/production/promotion/deeplinks)
3. **Monitoramento.** O backend acompanha os processos que iniciou e lê os logs do Roblox de forma incremental para detectar eventos como entrada e queda. A retomada reutiliza o destino salvo. A captura roda em um processo auxiliar com limite de tempo. [Monitoramento](src-tauri/src/sessions.rs) · [Captura e integração Win32](src-tauri/src/native.rs)
4. **Desempenho.** [`optimizer.rs`](src-tauri/src/optimizer.rs) aplica ajustes Win32 por processo de conta alternativa. [`fastflags.rs`](src-tauri/src/fastflags.rs) prepara e restaura o Potato Mode. [`fps.rs`](src-tauri/src/fps.rs) altera o limite de FPS no arquivo de preferências do Roblox.

| Caminho | Responsabilidade |
| --- | --- |
| [`src/main.ts`](src/main.ts) | Telas, navegação, formulários e chamadas ao backend. |
| [`src/appearance.ts`](src/appearance.ts), [`src/sonar.ts`](src/sonar.ts) | Temas, prévia de cores e animação do fundo. |
| [`src-tauri/src/main.rs`](src-tauri/src/main.rs) | Inicialização do Tauri, bandeja e registro dos comandos. |
| [`src-tauri/src/webhook.rs`](src-tauri/src/webhook.rs) | Fila e entrega dos alertas opcionais. |
| [`scripts/`](scripts/) | Compilação local, empacotamento e janela personalizada do instalador. |

## Últimas atualizações

| Versão | O que mudou |
| --- | --- |
| **0.2.19** | Adicionou **Buscar atualizações** em Configurações. O IdleStrap verifica a assinatura do pacote, solicita o fechamento das janelas do Roblox e reabre ao final da instalação. |
| **0.2.18** | Adicionou **Novidades** no rodapé de Configurações, com as cinco versões mais recentes e notas curtas sobre correções, melhorias e adições. |
| **0.2.17** | Corrigiu a reconexão presa em «Reconexão agendada». Se o cliente passar do prazo de fechamento normal, o IdleStrap solicita o encerramento do processo rastreado e espera a confirmação da saída antes de relançar. Falhas ficam registradas em **Atividade**. O setup personalizado inclui essa versão. |
| **0.2.16** | Ajustou a simetria, a altura e os espaçamentos das abas. A última fileira de **Jogar** fica centralizada quando a janela estreita. |
| **0.2.15** | Redesenhou as abas de **Jogar**, **Sessões** e **Configurações**, com ícones próprios, menos bordas e transição suave na seleção. |
| **0.2.14** | Refez a leitura incremental dos logs para reconhecer desconexões em arquivos grandes e esperar o fim de uma linha escrita em partes. |
| **0.2.12** | Adicionou o instalador personalizado com janela sem moldura, botões próprios e animação de sonar. |

Na 0.2.17, **45 testes Rust** passaram. A reconexão foi validada com uma conta em um cliente real e um erro 256 simulado em um log isolado. O novo cliente voltou ao mesmo jogo e o instalador foi conferido contra o executável da versão.

## Compilar e testar

No Windows, use Node.js, pnpm, Rust com alvo MSVC e os pré-requisitos do Tauri. [Guia de preparação do ambiente](https://v2.tauri.app/start/prerequisites/)

```powershell
pnpm install --frozen-lockfile
pnpm tauri dev
```

```powershell
pnpm test
cargo test --locked --manifest-path src-tauri/Cargo.toml
pnpm tauri build
```

Para rodar apenas o teste público da API do Roblox, sem usar uma conta, execute `cargo test --manifest-path src-tauri/Cargo.toml public_roblox_smoke -- --ignored`. Para separar a pasta de dados usada no desenvolvimento, defina a variável `IDLESTRAP_DATA_DIR`.

O build do Tauri gera o pacote NSIS. O script [`build-setup-window.ps1`](scripts/build-setup-window.ps1) usa esse pacote para montar o instalador personalizado e lê a versão diretamente dos metadados do pacote interno.

Ao publicar uma versão estável no GitHub Releases, anexe o setup com o nome `IdleStrapInstaller.exe` para manter o link de download direto funcionando.

Para o updater, anexe também o pacote interno NSIS e o manifesto `latest.json` da mesma versão. No manifesto, configure a URL do pacote NSIS em `platforms.windows-x86_64.url` e o conteúdo da assinatura correspondente em `platforms.windows-x86_64.signature`. A assinatura deve incluir a versão anunciada. Guarde a chave privada e sua senha fora do repositório. [Documentação do updater do Tauri](https://v2.tauri.app/plugin/updater/)

Ao preparar uma versão, registre as mudanças no início de [`src/release-notes.ts`](src/release-notes.ts). A interface mostra as cinco entradas mais recentes.

## Dúvidas frequentes

**O Potato Mode vale só para a Alt?** As opções de CPU, memória e janela são por conta alternativa. O Potato Mode altera a instalação selecionada do Roblox, então afeta todas as contas que abrirem essa versão enquanto estiver ativo.

**Fechei a janela e o IdleStrap continua rodando.** Abra a bandeja do Windows e escolha **Sair do IdleStrap** se quiser encerrar o aplicativo.

**Onde vejo por que uma sessão caiu?** Abra **Sessões → Atividade** e escolha **Alertas e quedas**. O motivo exibido depende dos eventos registrados pelo cliente do Roblox.

## Contribuições

Para relatar um bug, abra uma issue com a versão do IdleStrap, a versão do Windows e os passos para reproduzir. Se incluir uma captura ou trecho do registro de atividade, oculte nomes de contas, links privados e dados de sessão. Para mudanças de código, descreva o comportamento alterado e os testes feitos na pull request.

## Créditos / Credits

**Português.** Obrigado a [Luan Macea e aos colaboradores do MultiAlt](https://github.com/luanmacea/MultiAlt), que inspiraram os fluxos de gerenciamento de contas e sessões do IdleStrap. A fonte Manrope acompanha sua [licença](public/licenses/manrope.txt).

**English.** Thanks to [Luan Macea and the MultiAlt contributors](https://github.com/luanmacea/MultiAlt) for inspiring IdleStrap’s account and session management workflows. The Manrope font ships with its [license](public/licenses/manrope.txt).
