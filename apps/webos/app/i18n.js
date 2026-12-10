(function () {
  var MESSAGES = {
    "pt-BR": {
      "nav.home": "Início",
      "nav.library": "Meus jogos",
      "nav.favorites": "Favoritos",
      "nav.pcs": "PCs na rede",
      "home.playNow": "Jogar agora",
      "home.details": "Detalhes",
      "home.continuePlaying": "Continuar jogando",
      "home.favorites": "Favoritos",
      "home.recentlyAdded": "Adicionados recentemente",
      "home.platforms": "Consoles na biblioteca",
      "home.playedTime": "{{time}} jogados",
      "home.neverPlayed": "Ainda não jogado",
      "detail.back": "Voltar",
      "connect.subtitle": "Sua biblioteca do PC na TV LG com o visual do ReEmu",
      "connect.savedTitle": "PCs conectados",
      "connect.noSaved": "Nenhum PC salvo ainda. Informe o IP exibido em Configurações › TV e Transmissão no ReEmu Desktop.",
      "connect.addTitle": "Conectar a um PC com ReEmu",
      "connect.hint": "Ative TV e Transmissão no ReEmu do PC, gere um PIN de 4 dígitos e informe o endereço abaixo.",
      "connect.ipLabel": "IP do PC na rede local",
      "connect.portLabel": "Porta LAN",
      "connect.pinLabel": "PIN (4 dígitos)",
      "connect.testBtn": "Testar conexão",
      "connect.pairBtn": "Parear e entrar",
      "connect.testing": "Verificando PC na rede…",
      "connect.foundHost": "PC encontrado: {{name}}. Digite o PIN para parear.",
      "connect.unreachable": "Não foi possível alcançar o PC. Confira IP, porta e se TV e Transmissão está ativo.",
      "connect.pinInvalid": "PIN incorreto ou expirado. Gere um novo PIN no ReEmu Desktop.",
      "connect.pairing": "Pareando com o PC…",
      "connect.removeHost": "Remover",
      "connect.discoveredTitle": "PCs na rede local",
      "connect.discoverBtn": "Buscar PCs na rede",
      "connect.discoverScanning": "Procurando PCs com ReEmu na rede Wi-Fi…",
      "connect.discoverIdle": "Toque em Buscar PCs na rede para localizar seu ReEmu Desktop automaticamente.",
      "connect.discoverNone": "Nenhum PC encontrado automaticamente. Confira se TV e Transmissão está ativo no PC ou informe o IP ao lado.",
      "connect.selectHost": "Selecionar",
      "library.all": "Todos ({{count}})",
      "library.resume": "Voltar ao jogo",
      "library.refresh": "Atualizar",
      "library.empty": "Nenhum jogo encontrado neste filtro.",
      "library.gamesCount": "{{count}} jogos",
      "library.sortRecent": "Ordenar: Recentes",
      "library.sortAlpha": "Ordenar: A–Z",
      "library.sortPlayed": "Ordenar: Mais jogados",
      "gamepad.none": "Controle no PC / Wi-Fi",
      "gamepad.active": "{{count}} controle(s) BT na TV",
      "player.resume": "Continuar jogando",
      "player.toggleAudio": "Ativar / silenciar áudio",
      "player.pauseCore": "Pausar / retomar jogo",
      "player.quickSave": "Salvar rápido",
      "player.quickLoad": "Carregar rápido",
      "player.backToLibrary": "Encerrar e voltar à biblioteca",
      "player.audioOn": "Áudio ativado",
      "player.audioOff": "Áudio silenciado",
      "player.saved": "Save rápido gravado",
      "player.loaded": "Save rápido carregado",
      "player.launching": "Iniciando jogo no PC…",
      "player.reconnecting": "Reconectando transmissão…",
      "player.colorRed": "Salvar",
      "player.colorGreen": "Carregar",
      "player.colorYellow": "Áudio",
      "player.colorBlue": "Guia",
      "hints.navigate": "Navegar",
      "hints.select": "Selecionar",
      "hints.back": "Voltar",
      "exit.title": "Sair do ReEmu TV?",
      "exit.message": "Você pode voltar a qualquer momento pela barra inicial da TV LG.",
      "exit.cancel": "Continuar no ReEmu",
      "exit.confirm": "Sair do aplicativo"
    },
    "en": {
      "nav.home": "Home",
      "nav.library": "My games",
      "nav.favorites": "Favorites",
      "nav.pcs": "Network PCs",
      "home.playNow": "Play now",
      "home.details": "Details",
      "home.continuePlaying": "Continue playing",
      "home.favorites": "Favorites",
      "home.recentlyAdded": "Recently added",
      "home.platforms": "Consoles in library",
      "home.playedTime": "{{time}} played",
      "home.neverPlayed": "Not played yet",
      "detail.back": "Back",
      "connect.subtitle": "Your PC game library on LG webOS with the ReEmu console look",
      "connect.savedTitle": "Saved PCs",
      "connect.noSaved": "No saved PC yet. Enter the IP shown in Settings › TV & Streaming on ReEmu Desktop.",
      "connect.addTitle": "Connect to a ReEmu PC",
      "connect.hint": "Enable TV & Streaming on ReEmu Desktop, generate a 4-digit PIN, and enter the address below.",
      "connect.ipLabel": "PC local IP address",
      "connect.portLabel": "LAN Port",
      "connect.pinLabel": "PIN (4 digits)",
      "connect.testBtn": "Test connection",
      "connect.pairBtn": "Pair & connect",
      "connect.testing": "Checking PC on network…",
      "connect.foundHost": "PC found: {{name}}. Enter the PIN to pair.",
      "connect.unreachable": "Could not reach PC. Check IP, port, and make sure TV & Streaming is enabled.",
      "connect.pinInvalid": "Invalid or expired PIN. Generate a new PIN in ReEmu Desktop.",
      "connect.pairing": "Pairing with PC…",
      "connect.removeHost": "Remove",
      "connect.discoveredTitle": "PCs on local network",
      "connect.discoverBtn": "Find PCs on network",
      "connect.discoverScanning": "Searching for ReEmu PCs on Wi-Fi…",
      "connect.discoverIdle": "Select Find PCs on network to automatically locate ReEmu Desktop.",
      "connect.discoverNone": "No PC found automatically. Make sure TV & Streaming is enabled on your PC or type the IP manually.",
      "connect.selectHost": "Select",
      "library.all": "All ({{count}})",
      "library.resume": "Resume game",
      "library.refresh": "Refresh",
      "library.empty": "No games found for this filter.",
      "library.gamesCount": "{{count}} games",
      "library.sortRecent": "Sort: Recent",
      "library.sortAlpha": "Sort: A–Z",
      "library.sortPlayed": "Sort: Most played",
      "gamepad.none": "PC / Wi-Fi controllers",
      "gamepad.active": "{{count}} BT gamepad(s) on TV",
      "player.resume": "Resume playing",
      "player.toggleAudio": "Toggle audio",
      "player.pauseCore": "Pause / resume game",
      "player.quickSave": "Quick save",
      "player.quickLoad": "Quick load",
      "player.backToLibrary": "Stop & return to library",
      "player.audioOn": "Audio enabled",
      "player.audioOff": "Audio muted",
      "player.saved": "Quick save created",
      "player.loaded": "Quick save loaded",
      "player.launching": "Launching game on PC…",
      "player.reconnecting": "Reconnecting stream…",
      "player.colorRed": "Save",
      "player.colorGreen": "Load",
      "player.colorYellow": "Audio",
      "player.colorBlue": "Guide",
      "hints.navigate": "Navigate",
      "hints.select": "Select",
      "hints.back": "Back",
      "exit.title": "Exit ReEmu TV?",
      "exit.message": "You can reopen ReEmu anytime from your LG TV home bar.",
      "exit.cancel": "Stay in ReEmu",
      "exit.confirm": "Exit app"
    },
    "es": {
      "nav.home": "Inicio",
      "nav.library": "Mis juegos",
      "nav.favorites": "Favoritos",
      "nav.pcs": "PCs en red",
      "home.playNow": "Jugar ahora",
      "home.details": "Detalles",
      "home.continuePlaying": "Seguir jugando",
      "home.favorites": "Favoritos",
      "home.recentlyAdded": "Añadidos recientemente",
      "home.platforms": "Consolas en biblioteca",
      "home.playedTime": "{{time}} jugados",
      "home.neverPlayed": "Aún sin jugar",
      "detail.back": "Volver",
      "connect.subtitle": "Tu biblioteca del PC en tu TV LG con el estilo de ReEmu",
      "connect.savedTitle": "PCs guardados",
      "connect.noSaved": "Aún no hay PCs guardados. Introduce la IP de Configuración › TV y transmisión en ReEmu Desktop.",
      "connect.addTitle": "Conectar a un PC con ReEmu",
      "connect.hint": "Activa TV y transmisión en ReEmu del PC, genera un PIN de 4 dígitos e introduce la dirección abajo.",
      "connect.ipLabel": "IP del PC en red local",
      "connect.portLabel": "Puerto LAN",
      "connect.pinLabel": "PIN (4 dígitos)",
      "connect.testBtn": "Probar conexión",
      "connect.pairBtn": "Vincular y entrar",
      "connect.testing": "Comprobando PC en la red…",
      "connect.foundHost": "PC encontrado: {{name}}. Introduce el PIN para vincular.",
      "connect.unreachable": "No se pudo conectar con el PC. Comprueba IP, puerto y TV y transmisión.",
      "connect.pinInvalid": "PIN incorrecto o caducado. Genera un nuevo PIN en ReEmu Desktop.",
      "connect.pairing": "Vinculando con el PC…",
      "connect.removeHost": "Quitar",
      "connect.discoveredTitle": "PCs en la red local",
      "connect.discoverBtn": "Buscar PCs en la red",
      "connect.discoverScanning": "Buscando PCs con ReEmu en la red Wi-Fi…",
      "connect.discoverIdle": "Pulsa Buscar PCs en la red para localizar ReEmu Desktop automáticamente.",
      "connect.discoverNone": "No se encontró ningún PC automáticamente. Comprueba que TV y transmisión esté activo o escribe la IP.",
      "connect.selectHost": "Elegir",
      "library.all": "Todos ({{count}})",
      "library.resume": "Volver al juego",
      "library.refresh": "Actualizar",
      "library.empty": "No se encontraron juegos en este filtro.",
      "library.gamesCount": "{{count}} juegos",
      "library.sortRecent": "Ordenar: Recientes",
      "library.sortAlpha": "Ordenar: A–Z",
      "library.sortPlayed": "Ordenar: Más jugados",
      "gamepad.none": "Mandos en PC / Wi-Fi",
      "gamepad.active": "{{count}} mando(s) BT en la TV",
      "player.resume": "Seguir jugando",
      "player.toggleAudio": "Activar / silenciar audio",
      "player.pauseCore": "Pausar / reanudar juego",
      "player.quickSave": "Guardado rápido",
      "player.quickLoad": "Carga rápida",
      "player.backToLibrary": "Salir y volver a la biblioteca",
      "player.audioOn": "Audio activado",
      "player.audioOff": "Audio silenciado",
      "player.saved": "Guardado rápido creado",
      "player.loaded": "Guardado rápido cargado",
      "player.launching": "Iniciando juego en el PC…",
      "player.reconnecting": "Reconectando transmisión…",
      "player.colorRed": "Guardar",
      "player.colorGreen": "Cargar",
      "player.colorYellow": "Audio",
      "player.colorBlue": "Guía",
      "hints.navigate": "Navegar",
      "hints.select": "Seleccionar",
      "hints.back": "Volver",
      "exit.title": "¿Salir de ReEmu TV?",
      "exit.message": "Puedes volver en cualquier momento desde la pantalla de inicio de tu TV LG.",
      "exit.cancel": "Seguir en ReEmu",
      "exit.confirm": "Salir de la aplicación"
    }
  };

  var ORDER = ["pt-BR", "en", "es"];

  function detectLang() {
    var saved = localStorage.getItem("reemu_webos_lang");
    if (saved && MESSAGES[saved]) return saved;
    var nav = (navigator.language || "pt-BR").toLowerCase();
    if (nav.indexOf("pt") === 0) return "pt-BR";
    if (nav.indexOf("es") === 0) return "es";
    return "en";
  }

  var currentLang = detectLang();

  function t(key, vars) {
    var dict = MESSAGES[currentLang] || MESSAGES["pt-BR"];
    var text = dict[key] || MESSAGES["pt-BR"][key] || key;
    if (vars) {
      Object.keys(vars).forEach(function (k) {
        text = text.replace("{{" + k + "}}", String(vars[k]));
      });
    }
    return text;
  }

  function applyTranslations() {
    document.documentElement.lang = currentLang;
    var nodes = document.querySelectorAll("[data-i18n]");
    for (var i = 0; i < nodes.length; i++) {
      nodes[i].textContent = t(nodes[i].getAttribute("data-i18n"));
    }
    var langBtn = document.getElementById("langToggleBtn");
    if (langBtn) langBtn.textContent = "Idioma: " + currentLang;
    var railLang = document.getElementById("railLangBtn");
    if (railLang) railLang.textContent = currentLang.slice(0, 2).toUpperCase();
  }

  function cycleLang() {
    var idx = ORDER.indexOf(currentLang);
    currentLang = ORDER[(idx + 1) % ORDER.length];
    localStorage.setItem("reemu_webos_lang", currentLang);
    applyTranslations();
  }

  window.ReemuI18n = {
    t: t,
    apply: applyTranslations,
    cycle: cycleLang,
    lang: function () { return currentLang; }
  };
})();
