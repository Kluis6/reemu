/**
 * `sandbox` dos players embutidos (YouTube e Twitch) no Radar de Criadores
 * e nos artigos.
 *
 * Fonte: HTML Living Standard, atributo `sandbox` do iframe
 * <https://html.spec.whatwg.org/multipage/iframe-embed-object.html#attr-iframe-sandbox>
 * e MDN <https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/iframe>.
 *
 * - `allow-scripts`: o player é JavaScript.
 * - `allow-same-origin`: mantém a origem real do player (sem ela vira origem
 *   opaca e o player perde cookies e armazenamento). O aviso da especificação
 *   sobre juntar esta chave com `allow-scripts` vale quando o conteúdo tem a
 *   mesma origem da página; aqui ele é sempre de youtube.com,
 *   youtube-nocookie.com ou twitch.tv (o `frame-src` do CSP só aceita essas).
 * - `allow-presentation`: transmitir para outra tela pela Presentation API.
 *
 * Ficam de fora de propósito: `allow-top-navigation*` (o player não pode
 * trocar a página do app), `allow-popups` (o app não trata janelas novas, e
 * "Abrir no navegador" já existe no diálogo), `allow-forms`, `allow-modals`,
 * `allow-downloads` e `allow-pointer-lock`.
 *
 * Tela cheia não é chave do `sandbox`: vem do `allow="fullscreen"` e do
 * `allowFullScreen` (Permissions Policy), que continuam no iframe.
 */
export const EMBED_SANDBOX = 'allow-scripts allow-same-origin allow-presentation'
