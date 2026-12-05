import { tokens } from "@fluentui/react-components";

/**
 * Sombra dos cards gerais do app (pedido do usuário, 2026-12-05): o card de
 * destaque da Início, o card geral das telas com painel (`pagePanel.card`:
 * Configurações, Conquistas, Radar, Mensagens, Minha Rede, Rankings) e os
 * cards soltos sobre a página. Fica de fora: cards de jogo e os cards de
 * opção das Configurações, e tudo que já está dentro de um card com sombra
 * (sombra sobre sombra embaça o degrau).
 *
 * `shadow8` = "raised cards" na escala de elevação do Fluent 2
 * (https://fluent2.microsoft.design/elevation).
 */
export const CARD_SHADOW = tokens.shadow8;
