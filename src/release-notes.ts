type Change = {
  kind: "Novo" | "Corrigido" | "Melhorado";
  text: string;
};

type Release = {
  version: string;
  changes: readonly Change[];
};

// Adicione cada nova versão no início da lista. A interface mostra as cinco mais recentes.
export const releaseNotes: readonly Release[] = [
  {
    version: "0.2.19",
    changes: [
      { kind: "Novo", text: "Busque e instale atualizações assinadas pelo próprio IdleStrap." },
    ],
  },
  {
    version: "0.2.18",
    changes: [
      { kind: "Novo", text: "Histórico das cinco últimas versões em Configurações." },
    ],
  },
  {
    version: "0.2.17",
    changes: [
      { kind: "Corrigido", text: "A reconexão podia ficar presa quando o Roblox demorava a fechar." },
      { kind: "Novo", text: "Falhas de fechamento aparecem na aba Atividade." },
    ],
  },
  {
    version: "0.2.16",
    changes: [
      { kind: "Melhorado", text: "Abas com espaçamento uniforme e última fileira de Jogar centralizada em janelas estreitas." },
    ],
  },
  {
    version: "0.2.15",
    changes: [
      { kind: "Melhorado", text: "Abas de Jogar, Sessões e Configurações com ícones e troca mais suave." },
    ],
  },
  {
    version: "0.2.14",
    changes: [
      { kind: "Corrigido", text: "A detecção de quedas podia falhar em logs grandes ou com linhas incompletas." },
    ],
  },
];
