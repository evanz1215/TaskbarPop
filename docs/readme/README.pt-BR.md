# TaskbarPop

[English](../../README.md) · [繁體中文](README.zh-Hant.md) · [简体中文](README.zh-Hans.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Español](README.es.md) · **Português (Brasil)** · [Français](README.fr.md) · [Deutsch](README.de.md)

Tenha uma dúzia de aplicativos à mão sem lotar a barra de tarefas. O TaskbarPop reúne todos em poucos ícones de grupo: clique em um e os aplicativos aparecem logo acima, prontos para abrir, alternar para a janela deles ou receber arquivos arrastados.

<img src="../images/demo.gif" width="720" alt="Abrir um grupo, adicionar um arquivo da área de trabalho, reordenar ícones, abrir um arquivo com um aplicativo, alternar para uma janela aberta e a grade">

*Em ordem: abrir um grupo, arrastar um arquivo da área de trabalho, reordenar arrastando, soltar um arquivo em um aplicativo para abri-lo, alternar para uma janela já aberta e a grade. A área de trabalho é uma ilustração; os grupos são desenhados pelo próprio TaskbarPop.*

<img src="../images/before-after.png" width="732" alt="Antes e depois: doze ícones de aplicativos na barra de tarefas, e os mesmos aplicativos em três grupos">

*Em cima: 12 aplicativos, 12 ícones. Embaixo: os mesmos 12 aplicativos em três grupos, com um deles aberto.*

- **Menos bagunça.** Um único ícone reúne até 12 aplicativos, arquivos, pastas ou sites.
- **Arrastar e soltar.** Arraste arquivos da área de trabalho, arraste ícones para reordenar ou solte um arquivo em um aplicativo para abri-lo.
- **Rápido de configurar.** Na primeira vez, ele encontra aplicativos comuns no seu PC e sugere grupos.
- **De volta às suas janelas.** Os aplicativos já abertos têm um pequeno ponto embaixo. Clique em um deles para voltar à janela dele.
- **Do seu jeito.** Duas disposições, três estilos, três animações e tema claro ou escuro.
- **9 idiomas.** Segue o idioma do Windows, ou você escolhe outro.

<img src="../images/styles.png" width="732" alt="Os três estilos: Círculos, Fundo compartilhado e Só ícones">

*Estilos, da esquerda para a direita: Círculos, Fundo compartilhado, Só ícones.*

## Instalação

Você precisa do Windows 11 ou do Windows 10 (22H2) de 64 bits com a barra de tarefas na parte inferior da tela. Não é preciso ser administrador nem instalar mais nada.

1. Baixe `TaskbarPop-Setup-x.y.z.exe` da [versão mais recente](../../../../releases/latest) e execute.
2. O instalador não é assinado, então o Windows pode mostrar “O Windows protegeu o computador”. Se você confia na origem do arquivo, escolha “Mais informações” e depois “Executar assim mesmo”.
3. A última página tem duas opções: “Criar um atalho na área de trabalho” e “Iniciar o TaskbarPop”. Desmarque as que não quiser.

Na primeira vez que abre, o TaskbarPop mostra três etapas:

1. **Escolha aplicativos para seus grupos.** Cada categoria marcada vira um grupo. Você pode mudar tudo depois.
2. **Coloque seus grupos na barra de tarefas.** Escolha “Colocar na barra de tarefas” em cada grupo e responda “Sim” se o Windows perguntar.
3. **Iniciar com o Windows.** Ative para que o primeiro clique depois de ligar o PC seja rápido.

Você pode pular as duas últimas e fazer isso depois na janela de configurações.

O TaskbarPop continua em segundo plano e mostra um ícone azul com três pontos brancos no canto direito da barra de tarefas. O Windows pode escondê-lo em “^”. Arraste-o para fora se quiser vê-lo sempre.

## Atualizações

O TaskbarPop se conecta ao GitHub uma vez por dia para procurar uma versão nova. Ele baixa a versão nova e a instala quando você está há 5 minutos sem usar o PC e não há nenhum aplicativo em tela cheia. Seus grupos, configurações e ícones fixados continuam como estão. Em uma conexão limitada, ele não verifica nem baixa nada sozinho.

- **Para desativar:** abra a janela de configurações, escolha “Sobre” e desative “Atualizar automaticamente”. Depois disso, o TaskbarPop não procura atualizações sozinho. Para saber a que ele se conecta, consulte [Privacidade e conexões](#privacidade-e-conexões).
- **Para atualizar na hora:** escolha “Verificar atualizações” na mesma página e depois “Atualizar agora”. Isso também funciona com as atualizações automáticas desativadas.
- **Para atualizar manualmente:** baixe o instalador da [versão mais recente](../../../../releases/latest) e execute. Faça isso uma vez se você tem a versão 1.0.0, que não se atualiza sozinha. Isso também conserta o TaskbarPop se faltou energia durante uma atualização.

## Colocar um grupo na barra de tarefas

Abra o TaskbarPop pelo menu Iniciar, selecione um grupo e marque “Mostrar na barra de tarefas”. Responda “Sim” se o Windows perguntar. Faça isso uma vez para cada grupo.

- **O Windows não pergunta:** o Windows 10 nunca pergunta. No Windows 11, verifique se as notificações do Windows estão ativadas. Se você já escolheu “Não” antes, talvez precise reiniciar o PC.
- **Para tirar um grupo da barra de tarefas:** clique com o botão direito no ícone e escolha “Desafixar da barra de tarefas”. No Windows 10, você também pode desmarcar a caixa. O Windows 11 não permite que programas desafixem ícones, então desmarcá-la não tem efeito.
- **Atalhos do menu Iniciar:** os grupos fixados também aparecem na pasta `TaskbarPop` do menu Iniciar. O Windows precisa desses atalhos, então não os apague.
- **A caixa “Mostrar na barra de tarefas” não aparece:** sua versão do Windows não oferece suporte. Abra `%USERPROFILE%\.taskbarpop\shortcuts`, use Shift + clique com o botão direito no atalho do grupo e escolha “Fixar na barra de tarefas”.

## Uso

| Para | Faça isto |
|---|---|
| Abrir ou fechar um grupo | Clique no ícone. Esc ou um clique em outro lugar também fecha. |
| Abrir um grupo pelo teclado | Pressione a tecla de atalho do grupo, por exemplo Ctrl+Alt+1. O primeiro aplicativo já fica selecionado, então você pode usar logo as setas para a esquerda e para a direita e Enter. Pressione a tecla de atalho de novo para fechar o grupo. A tecla de atalho é definida na página “Grupos” das configurações. |
| Abrir um aplicativo | Clique nele, ou selecione com as setas para a esquerda e para a direita e pressione Enter. Na grade, as setas para cima e para baixo mudam de linha. Se ele já estiver aberto, a janela dele vem para a frente. |
| Abrir um aplicativo com uma tecla | Em um grupo aberto, pressione de 1 a 9 para os nove primeiros aplicativos, ou 0 para o décimo. O teclado numérico também funciona. Com a tecla Shift pressionada, o aplicativo é iniciado de novo mesmo que já esteja aberto. |
| Abrir tudo de um grupo | Pressione Ctrl+Enter no grupo aberto, ou clique com o botão direito em um aplicativo e escolha “Abrir tudo”. Os aplicativos que já têm uma janela aberta são ignorados. Arquivos, pastas e sites sempre são abertos. |
| Iniciar novamente um aplicativo aberto | Clique nele com o botão direito e escolha “Abrir nova janela”. Você também pode clicar nele com a tecla Shift pressionada ou com o botão do meio. |
| Escolher uma janela de um aplicativo | Clique nele com o botão direito e escolha a janela no início do menu. As janelas aparecem quando o aplicativo tem duas ou mais, até 9, começando pela última que você usou. |
| Executar um aplicativo como administrador | Clique nele com o botão direito e escolha “Executar como administrador”. Para fazer isso sempre, escolha “Sempre executar como administrador” ou clique no escudo ao lado do aplicativo nas configurações. O Windows ainda pode pedir confirmação. Só aparece nos aplicativos compatíveis. |
| Adicionar algo a um grupo | Abra o grupo e arraste arquivos, pastas ou atalhos da área de trabalho ou do Explorador de Arquivos para um espaço vazio dele. Seus arquivos ficam onde estão. |
| Abrir um arquivo com um aplicativo | Abra o grupo e arraste o arquivo da área de trabalho ou do Explorador de Arquivos até o aplicativo. Atalhos, programas e pastas são adicionados ao grupo. |
| Reordenar aplicativos | Arraste um ícone para o novo lugar no grupo aberto. |
| Mover um aplicativo para outro grupo | Arraste o ícone até o ícone do outro grupo na barra de tarefas. Esse grupo precisa estar fixado e visível ali. |
| Mudar a disposição | Abra as configurações, escolha “Aparência” e, em “Disposição”, escolha “Arco” ou “Grade”. Vale para todos os grupos. |
| Mudar o estilo | Clique com o botão direito em um aplicativo de um grupo aberto e escolha “Círculos”, “Fundo compartilhado” ou “Só ícones”. |
| Abrir as configurações | Clique no ícone do TaskbarPop no canto direito da barra de tarefas ou abra o TaskbarPop pelo menu Iniciar. |
| Sair | Clique com o botão direito no ícone do TaskbarPop no canto direito da barra de tarefas e escolha “Sair”. Clicar em qualquer grupo inicia o programa de novo. |

Enquanto você arrasta, um texto ao lado do ponteiro diz o que acontece ao soltar. Nada muda antes disso. Para cancelar, pressione Esc ou solte em qualquer outro lugar.

Um pequeno ponto embaixo de um aplicativo indica que ele tem uma janela aberta. Se houver várias, você volta à última que usou, e clicar de novo passa pelas outras, uma de cada vez. Com duas janelas há dois pontos, e com três ou mais, três. Um aplicativo que só tem um ícone no canto direito da barra de tarefas, sem nenhuma janela, não tem ponto. Clicar nele inicia o aplicativo normalmente.

As teclas de atalho só funcionam enquanto o TaskbarPop está em execução, por isso é bom ativar “Iniciar com o Windows”. Um grupo que não está na barra de tarefas abre no centro da parte inferior da tela em que o ponteiro do mouse está. Em teclados com a tecla AltGr, AltGr equivale a Ctrl+Alt, então uma tecla de atalho como Ctrl+Alt+Q pode impedir você de digitar o caractere feito com AltGr+Q.

## Configurações

<img src="../images/settings.png" width="700" alt="A página “Grupos” da janela de configurações">

As mudanças são salvas automaticamente e valem na próxima vez que você abrir um grupo.

- **Grupos:** crie, renomeie e exclua grupos. Adicione, remova e reordene aplicativos. Você também pode arrastar arquivos e atalhos para um grupo. Clique no ícone de um grupo ou aplicativo para usar sua própria imagem: PNG, JPG, BMP, ICO ou o ícone de um programa ou atalho. Escolha “Adicionar site…” para adicionar um site: o nome e o ícone são opcionais e, se você não escolher um ícone, o TaskbarPop tenta usar o do site. Os itens que não são encontrados ficam marcados, e com “Localizar…” você pode indicar o novo local. Para dar uma tecla de atalho a um grupo, clique no botão pequeno “Tecla de atalho”, abaixo do nome do grupo. Na caixa que se abre, clique no campo e pressione as teclas que quiser, por exemplo Ctrl+Alt+1. A tecla de atalho é salva na hora; pressione Esc para cancelar. Depois, o botão mostra a tecla de atalho. Para desativá-la sem perdê-la, clique no botão e desmarque “Ativar a tecla de atalho”. Letras e números precisam de duas das teclas Ctrl, Alt e Shift, e F1 a F12 precisam de Ctrl ou Alt. Alt+F4 e a tecla Windows não podem ser usadas.
- **Aparência:** escolha a disposição, o estilo, a animação e o tema, com prévia.
- **Geral:** escolha o idioma, se o TaskbarPop inicia com o Windows e se clicar em um aplicativo aberto alterna para a janela dele. Quatro opções mudam o comportamento de um grupo aberto: “Fechar quando o ponteiro sair” (desativada no início), “Mostrar nomes dos aplicativos”, “Mostrar pontos nos aplicativos em execução” e “Mostrar a dica de nova janela”.
- **Backup e transferência:** no fim da página “Geral”, escolha “Exportar…” para salvar os grupos, as configurações e os ícones personalizados em um arquivo. Em outro PC, ou para voltar a um estado anterior, escolha “Importar…”. O conteúdo do arquivo é mostrado primeiro; ao importar, todos os grupos e configurações atuais são substituídos, sem mesclar. Antes disso é feito um backup, e por 30 segundos você pode escolher “Desfazer”. As atualizações automáticas não fazem parte do arquivo, então cada PC mantém a própria opção. “Sempre executar como administrador” só é mantido se você marcar essa opção ao importar. Os grupos com outro nome ou que não estão no arquivo precisam ser fixados de novo na barra de tarefas.
- **Sobre:** veja a versão, verifique se há atualizações e escolha se o TaskbarPop se atualiza automaticamente. Em “Relatos de problemas”, você pode abrir o arquivo de log, copiar as informações de diagnóstico e relatar um problema. Você também pode abrir a página do projeto no GitHub e a licença.

Se você renomear um grupo já fixado, desafixe e fixe de novo para atualizar o nome na barra de tarefas.

## Editar os arquivos de configuração

Você também pode editar os grupos como texto em `%USERPROFILE%\.taskbarpop\groups.json`:

```json
{
  "groups": [
    {
      "id": "dev",
      "name": "Desenvolvimento",
      "items": [
        { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
        { "name": "Meus projetos", "path": "%USERPROFILE%\\repos" },
        { "name": "GitHub", "path": "https://github.com" }
      ]
    }
  ]
}
```

- `id`: letras minúsculas sem acento, números e hifens, até 32 caracteres. Não mude depois de fixar o grupo.
- `name`: o nome que você vê. Também é o nome do atalho.
- `items`: até 12. Cada um leva um `appId` ou um `path`. O `path` pode ser um programa, arquivo, pasta, atalho ou endereço da web. Escreva cada barra invertida como `\\`.
- `admin`: opcional, em cada aplicativo. Com `true`, esse aplicativo é sempre executado como administrador.
- `icon`: aparece em um grupo ou aplicativo quando você escolhe sua própria imagem nas configurações. É o nome de um arquivo em `%USERPROFILE%\.taskbarpop\custom-icons`. Apague-o para voltar ao ícone original.
- `hotkey`: opcional, em um grupo. É a tecla de atalho que abre o grupo, por exemplo `"Ctrl+Alt+1"`. Segue as mesmas regras das configurações; se não seguir, é ignorada. Se dois grupos tiverem a mesma tecla de atalho, ela só funciona no primeiro.
- `hotkeyOff`: opcional, em um grupo. `true` desativa a tecla de atalho do grupo, mas a mantém no arquivo. Assim, outro grupo pode usar a mesma tecla de atalho.

Para encontrar um `appId`, troque `code` por parte do nome do aplicativo:

```powershell
Get-StartApps code
```

Mudanças nos aplicativos aparecem na próxima vez que você abrir o grupo. Depois de criar, excluir ou renomear um grupo, execute isto para atualizar os atalhos e então fixe os grupos novos:

```powershell
& "$env:USERPROFILE\.taskbarpop\app\TaskbarPop.exe" --install
```

Uma tecla de atalho que você adicionar ou mudar aqui funciona depois que você abrir qualquer grupo ou reiniciar o TaskbarPop.

Tanto a janela de configurações quanto arrastar em um grupo aberto alteram `groups.json`, e o TaskbarPop faz backup dele em `%USERPROFILE%\.taskbarpop\backups`. A janela de configurações faz o backup antes da primeira alteração. Ao arrastar, o backup é feito antes da primeira alteração do dia, e de novo se o arquivo tiver sido alterado em outro lugar nesse meio-tempo. São mantidos os 10 backups mais recentes, além do arquivo original. Quando o TaskbarPop altera o arquivo, os comentários e a formatação se perdem.

A disposição, o estilo, a animação, o tema, o idioma, o que acontece ao clicar em um aplicativo aberto, as quatro opções dos grupos abertos e as atualizações automáticas ficam em `settings.json`, na mesma pasta:

| Opção | Valores |
|---|---|
| `layout` | `arc`, `grid` |
| `style` | `circle`, `fan`, `bare` |
| `feel` | `smooth`, `soft`, `bouncy` |
| `theme` | `system`, `light`, `dark` |
| `language` | `system`, `en`, `zh-Hant`, `zh-Hans`, `ja`, `ko`, `es`, `pt-BR`, `fr`, `de` |
| `whenRunning` | `switch`, `launch` |
| `collapseOnLeave` | `on`, `off` |
| `showNames` | `on`, `off` |
| `showDots` | `on`, `off` |
| `showHint` | `on`, `off` |
| `autoUpdate` | `on`, `off` |

## Tamanho e recursos

| Item | Medição (versão 2.6.0) |
|---|---|
| Memória em segundo plano | 10,6 MB na coluna “Memória” do Gerenciador de Tarefas (14,0 MB de bytes particulares), medido com a versão 2.5.0 |
| CPU em repouso | 0% (0 ms de tempo de processador em 60 segundos) |
| Instalador | 7,3 MB |
| Instalado | 28,5 MB, incluindo o desinstalador |

Medido com a versão 2.6.0, exceto a memória, que foi medida com a versão 2.5.0 após 6 minutos em segundo plano. O PC tinha Windows 11 26H2 (compilação 26300.10251), um Intel Core i9-10900KF e 32 GB de memória (64 GB quando o uso de memória foi medido). No seu PC, os valores podem ser diferentes. A janela de configurações é um programa separado que só é executado enquanto está aberta, por isso não entra na conta. Para medir no seu PC, execute `pwsh scripts\measure.ps1` a partir do código-fonte.

## Comparação com outras ferramentas

Segundo a página oficial de cada ferramenta e, no caso do Taskbar Groups, também as notas de versão, consultadas em 30 de dezembro de 2026: [Taskbar Groups](https://github.com/tjackenpacken/taskbar-groups), [Stacky](https://github.com/pawelt/stacky) e [Start11](https://www.stardock.com/products/start11/). “Não mencionado” significa que essas fontes não informam, não que o recurso não exista.

| Recurso | TaskbarPop | Taskbar Groups | Stacky | Start11 |
|---|---|---|---|---|
| Preço e licença | Grátis, MIT | Grátis, MIT | Grátis, Apache-2.0 | Pago, comercial |
| Situação das versões | [Versão mais recente](../../../../releases/latest) | A mais recente é a v0.2.0.0, um pré-lançamento | Não é mais mantido | A mais recente é a v3 |
| Versões do Windows | 11 e 10 (22H2), 64 bits | Não mencionado | Não mencionado | 11 e 10 |
| Como funciona | Ícones de grupo na barra de tarefas do Windows que abrem em arco ou grade | Um atalho fixado na barra de tarefas abre um grupo | Uma pasta de atalhos vira um menu na barra de tarefas | Substitui o menu Iniciar e personaliza a barra de tarefas; Alt + arrastar agrupa aplicativos da barra de tarefas |
| O que cabe em um grupo | Até 12 aplicativos, arquivos, pastas, atalhos e sites | Aplicativos, pastas, atalhos .lnk e jogos do Steam | Atalhos | Aplicativos da barra de tarefas; um grupo fixado pode iniciar vários aplicativos com um clique |
| Tecla de atalho para abrir um grupo | Sim | Não mencionado | Não mencionado | Não mencionado |
| Teclas em um grupo aberto | Setas e Enter; 1–0 abrem itens, Ctrl+Enter abre todos os que ainda não estão abertos | 1–0 abrem itens, Ctrl+Enter abre todos | Não mencionado | Não mencionado |
| Alternar para uma janela já aberta | Sim | Não mencionado | Não mencionado | Não mencionado |
| Ícones personalizados | PNG, JPG, BMP, ICO ou o ícone de um programa ou atalho | PNG, JPG, ICO, EXE, LNK | Não mencionado | Não mencionado |
| Atualizações automáticas | Sim, podem ser desativadas | Não mencionado | Não mencionado | Não mencionado |
| Idiomas da interface | 9 | Não mencionado | Não mencionado | 9 |
| Posição da barra de tarefas | Só na parte inferior da tela | Também vertical e na parte superior | Não mencionado | Também vertical |
| Instalador com assinatura digital | Ainda não | Não mencionado | Não mencionado | Não mencionado |

## Privacidade e conexões

O TaskbarPop não coleta nenhum dado: não há contas, estatísticas de uso nem anúncios. Ele só se conecta à Internet em dois casos:

- **Atualizações:** ele se conecta ao GitHub uma vez por dia para procurar uma versão nova, e também quando você escolhe “Verificar atualizações”. Para que ele não faça isso todos os dias, abra a janela de configurações, escolha “Sobre” e desative “Atualizar automaticamente”.
- **Ícones de sites:** quando você adiciona um site com “Adicionar site…” e não escolhe um ícone, ele pede uma vez a esse site o ícone dele (`/favicon.ico`). Se o site redirecionar, ele segue o redirecionamento até o local indicado, no máximo 3 vezes. Ele não envia cookies nem lê a página. Se você escolher seu próprio ícone, ele não se conecta.

Seus grupos, configurações e ícones ficam somente no seu PC, em `%USERPROFILE%\.taskbarpop`. “Copiar informações de diagnóstico” apenas copia um texto para a área de transferência; nada é enviado a menos que você mesmo o cole em algum lugar.

## Desinstalação

1. Clique com o botão direito em cada grupo na barra de tarefas e escolha “Desafixar da barra de tarefas”.
2. No Windows, abra Configurações → Aplicativos → Aplicativos instalados (“Aplicativos e recursos” no Windows 10), encontre o TaskbarPop e escolha “Desinstalar”.

Seus grupos e configurações ficam em `%USERPROFILE%\.taskbarpop` caso você instale de novo. Apague essa pasta se não quiser mantê-los.

## Desenvolvimento

Veja o [guia de desenvolvimento (em inglês)](../development.md) para compilar, testar ou traduzir o TaskbarPop.

## Licença

O TaskbarPop é distribuído sob a [licença MIT](../../LICENSE).
