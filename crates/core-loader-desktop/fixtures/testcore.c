/* Core libretro fake, só pra testes do loader. Software-only, RGB565,
 * 64x48, 60fps. Se o conteúdo do "jogo" começar com "HW", declara
 * SET_HW_RENDER (context type OpenGL core 3.3 + depth) pra exercitar a
 * detecção de requisitos e a negociação de contexto GL. */

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Exportar as funções da DLL: no MSVC só sai na tabela de exports o que for
 * `__declspec(dllexport)` — sem isto a DLL do Windows não exportava nada e o
 * loader falhava em `GetProcAddress`. Mesma definição do `libretro.h`
 * oficial (libretro-common): `RETRO_API` = `__declspec(dllexport)` no
 * Windows, visibilidade padrão no resto. */
#if defined(_WIN32)
#define RETRO_API __declspec(dllexport)
#else
#define RETRO_API __attribute__((visibility("default")))
#endif

typedef bool (*retro_environment_t)(unsigned, void *);
typedef void (*retro_video_refresh_t)(const void *, unsigned, unsigned, size_t);
typedef void (*retro_audio_sample_t)(int16_t, int16_t);
typedef size_t (*retro_audio_sample_batch_t)(const int16_t *, size_t);
typedef void (*retro_input_poll_t)(void);
typedef int16_t (*retro_input_state_t)(unsigned, unsigned, unsigned, unsigned);

struct retro_game_geometry {
   unsigned base_width, base_height, max_width, max_height;
   float aspect_ratio;
};
struct retro_system_timing {
   double fps, sample_rate;
};
struct retro_system_av_info {
   struct retro_game_geometry geometry;
   struct retro_system_timing timing;
};
struct retro_system_info {
   const char *library_name, *library_version, *valid_extensions;
   bool need_fullpath, block_extract;
};
struct retro_game_info {
   const char *path;
   const void *data;
   size_t size;
   const char *meta;
};

typedef void (*retro_hw_context_reset_t)(void);
typedef uintptr_t (*retro_hw_get_current_framebuffer_t)(void);
typedef void (*retro_proc_address_t)(void);
typedef retro_proc_address_t (*retro_hw_get_proc_address_t)(const char *);
struct retro_hw_render_callback {
   unsigned context_type;
   retro_hw_context_reset_t context_reset;
   retro_hw_get_current_framebuffer_t get_current_framebuffer;
   retro_hw_get_proc_address_t get_proc_address;
   bool depth, stencil, bottom_left_origin;
   unsigned version_major, version_minor;
   bool cache_context;
   retro_hw_context_reset_t context_destroy;
   bool debug_context;
};

#define RETRO_ENVIRONMENT_SET_HW_RENDER 14
#define RETRO_ENVIRONMENT_SET_PIXEL_FORMAT 10
#define RETRO_ENVIRONMENT_GET_VARIABLE 15
#define RETRO_ENVIRONMENT_SET_VARIABLES 16
#define RETRO_ENVIRONMENT_SET_GEOMETRY 37 /* libretro.h */
#define RETRO_ENVIRONMENT_SET_MEMORY_MAPS (36 | 0x10000) /* libretro.h */
#define RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE (47 | 0x10000) /* libretro.h */
#define RETRO_ENVIRONMENT_GET_INPUT_BITMASKS (51 | 0x10000) /* libretro.h */
#define RETRO_DEVICE_JOYPAD 1
#define RETRO_DEVICE_ID_JOYPAD_MASK 256
#define RETRO_PIXEL_FORMAT_RGB565 2
#define RETRO_HW_CONTEXT_OPENGL_CORE 3
/* libretro.h: `RETRO_HW_FRAME_BUFFER_VALID ((void*)-1)`. */
#define RETRO_HW_FRAME_BUFFER_VALID ((void *)-1)
#if defined(_WIN32)
#define TESTCORE_GLAPI __stdcall
#else
#define TESTCORE_GLAPI
#endif
/* Tokens do GL (glext.h do registro Khronos). */
#define TESTCORE_GL_FRAMEBUFFER 0x8D40
#define TESTCORE_GL_COLOR_BUFFER_BIT 0x00004000
typedef void (TESTCORE_GLAPI *tc_clear_color_t)(float, float, float, float);
typedef void (TESTCORE_GLAPI *tc_clear_t)(unsigned);
typedef void (TESTCORE_GLAPI *tc_bind_fb_t)(unsigned, unsigned);

struct retro_variable {
   const char *key;
   const char *value;
};

struct retro_memory_descriptor {
   uint64_t flags;
   void *ptr;
   size_t offset;
   size_t start;
   size_t select;
   size_t disconnect;
   size_t len;
   const char *addrspace;
};

struct retro_memory_map {
   const struct retro_memory_descriptor *descriptors;
   unsigned num_descriptors;
};

#define FB_W 64
#define FB_H 48

static retro_environment_t env_cb;
static retro_video_refresh_t video_cb;
static retro_audio_sample_batch_t audio_batch_cb;
static retro_audio_sample_t audio_sample_cb;
static retro_input_poll_t input_poll_cb;
static retro_input_state_t input_state_cb;

static uint16_t fb[FB_W * FB_H];
static unsigned frame_n;

/* Modo "HWD": HW render que DESENHA (limpa o FBO do frontend de magenta via
   GL) e entrega `RETRO_HW_FRAME_BUFFER_VALID` — exercita o caminho de quadro
   de hardware de ponta a ponta. */
static bool hw_draw;
static struct retro_hw_render_callback hw_cb;

/* SAVE_RAM de 64 bytes, pré-carregada com um padrão reconhecível — deixa o
   `emu-session` exercitar o fluxo de battery save de verdade. SRAM[2] recebe
   o valor atual da core option `testcore_mark` a cada `retro_run`; SRAM[7], a
   resposta do ambiente 47 (3 = vídeo e áudio ligados, 0 = headless);
   SRAM[8..12], little endian, conta os frames rodados com vídeo e áudio
   desligados (headless), fora do savestate e da WRAM hasheada: o harness de
   netplay lê a contagem no fim para provar que a re-simulação roda headless. */
static unsigned char testcore_sram[64] = {0xA5, 0x5A};
/* WRAM[0..4] é um padrão fixo (o teste de MMAP lê); WRAM[8..16] espelha, a cada
   `retro_run`, o frame e o input das portas 0 e 1 (`mirror_to_wram`). */
static unsigned char testcore_wram[256] = {0x11, 0x22, 0x33, 0x44};

RETRO_API void retro_set_environment(retro_environment_t cb) {
   env_cb = cb;
   struct retro_variable vars[] = {
      {"testcore_speed", "Velocidade; normal|turbo|lento"},
      {"testcore_mark", "Marca no SRAM; A|B|C"},
      {"testcore_av", "Ambiente 47; obedece|ignora"},
      {0, 0},
   };
   if (cb)
      cb(RETRO_ENVIRONMENT_SET_VARIABLES, vars);
}
RETRO_API void retro_set_video_refresh(retro_video_refresh_t cb) { video_cb = cb; }
RETRO_API void retro_set_audio_sample(retro_audio_sample_t cb) { audio_sample_cb = cb; }
RETRO_API void retro_set_audio_sample_batch(retro_audio_sample_batch_t cb) { audio_batch_cb = cb; }
RETRO_API void retro_set_input_poll(retro_input_poll_t cb) { input_poll_cb = cb; }
RETRO_API void retro_set_input_state(retro_input_state_t cb) { input_state_cb = cb; }

RETRO_API unsigned retro_api_version(void) { return 1; }
#define RETRO_ENVIRONMENT_GET_LOG_INTERFACE 27 /* libretro.h */
typedef void (*log_printf_t)(unsigned level, const char *fmt, ...);
struct log_callback { log_printf_t log; };

/* Como o VBA-M: pede a interface de log e usa SEM checar se veio nula.
 * Se o frontend não entregar o callback, todo teste que carrega este core
 * cai aqui (regressão: vbam_libretro morria no retro_init). */
#define RETRO_ENVIRONMENT_SET_CONTROLLER_INFO 35 /* libretro.h */
struct controller_description { const char *desc; unsigned id; };
struct controller_info { const struct controller_description *types; unsigned num_types; };

RETRO_API void retro_init(void) {
   struct log_callback log = { 0 };
   static const struct controller_description pad[] = { { "RetroPad", 1 } };
   static const struct controller_info ports[] = { { pad, 1 }, { pad, 1 }, { 0, 0 } };
   frame_n = 0;
   testcore_sram[6] = 0;
   env_cb(RETRO_ENVIRONMENT_SET_CONTROLLER_INFO, (void *)ports);
   env_cb(RETRO_ENVIRONMENT_GET_LOG_INTERFACE, &log);
   log.log(1, "testcore: init %d\n", 42);
}
RETRO_API void retro_deinit(void) {}

RETRO_API void retro_get_system_info(struct retro_system_info *info) {
   memset(info, 0, sizeof(*info));
   info->library_name = "reemu-testcore";
   info->library_version = "0.1.0";
   info->valid_extensions = "test|bin";
   info->need_fullpath = false;
   info->block_extract = false;
}

RETRO_API void retro_get_system_av_info(struct retro_system_av_info *info) {
   info->geometry.base_width = FB_W;
   info->geometry.base_height = FB_H;
   info->geometry.max_width = FB_W;
   info->geometry.max_height = FB_H;
   info->geometry.aspect_ratio = (float)FB_W / (float)FB_H;
   info->timing.fps = 60.0;
   info->timing.sample_rate = 32000.0;
}

/* Portas que o frontend configurou como RETRO_DEVICE_JOYPAD (1) — bit N =
   porta N, espelhado em SRAM[6]. Como o flycast, este core declara 2 portas
   (SET_CONTROLLER_INFO no retro_init) e espera o frontend ligá-las. */
RETRO_API void retro_set_controller_port_device(unsigned port, unsigned device) {
   if (device == 1 && port < 8)
      testcore_sram[6] |= (unsigned char)(1u << port);
}
RETRO_API void retro_reset(void) { frame_n = 0; }

/* Como um core real: pergunta se o frontend suporta bitmask e, se sim,
   lê todos os botões da porta 0 de uma vez — espelhados em SRAM[4..6]. */
static int has_bitmasks = 0;

/* ROM começando com "GEOM": a partir do 3º quadro o core pede
   `SET_GEOMETRY` com proporção 2.0 — testa a mudança em runtime. */
static int geometry_test = 0;

RETRO_API bool retro_load_game(const struct retro_game_info *game) {
   enum { fmt = RETRO_PIXEL_FORMAT_RGB565 };
   unsigned pf = RETRO_PIXEL_FORMAT_RGB565;
   if (env_cb)
      env_cb(RETRO_ENVIRONMENT_SET_PIXEL_FORMAT, &pf);

   has_bitmasks = env_cb && env_cb(RETRO_ENVIRONMENT_GET_INPUT_BITMASKS, NULL);
   geometry_test = game && game->data && game->size >= 4 &&
                   memcmp(game->data, "GEOM", 4) == 0;

   if (game && game->data && game->size >= 4 &&
       memcmp(game->data, "MMAP", 4) == 0 && env_cb) {
      char local_space[8] = "WRAM";
      struct retro_memory_descriptor descs[1];
      struct retro_memory_map mmap;
      memset(descs, 0, sizeof(descs));
      descs[0].flags = 4; /* RETRO_MEMDESC_SYSTEM_RAM */
      descs[0].ptr = testcore_wram;
      descs[0].start = 0x7E0000;
      descs[0].len = sizeof(testcore_wram);
      descs[0].addrspace = local_space;
      mmap.descriptors = descs;
      mmap.num_descriptors = 1;
      env_cb(RETRO_ENVIRONMENT_SET_MEMORY_MAPS, &mmap);
      /* Limpa a string na pilha pra provar que o frontend copiou `addrspace`. */
      memset(local_space, 0, sizeof(local_space));
   }

   if (game && game->data && game->size >= 2 &&
       memcmp(game->data, "HW", 2) == 0) {
      struct retro_hw_render_callback hw;
      memset(&hw, 0, sizeof(hw));
      hw.context_type = RETRO_HW_CONTEXT_OPENGL_CORE;
      hw.version_major = 3;
      hw.version_minor = 3;
      hw.depth = true;
      if (env_cb)
         env_cb(RETRO_ENVIRONMENT_SET_HW_RENDER, &hw);
      /* O frontend preenche `get_current_framebuffer`/`get_proc_address`. */
      hw_cb = hw;
      hw_draw = game->size >= 3 && memcmp(game->data, "HWD", 3) == 0;
   }
   return true;
}

RETRO_API void retro_unload_game(void) {}
RETRO_API unsigned retro_get_region(void) { return 0; }
RETRO_API bool retro_load_game_special(unsigned t, const struct retro_game_info *i, size_t n) {
   (void)t;
   (void)i;
   (void)n;
   return false;
}

/* Input lido no frame corrente, uma máscara por porta (bitmask). */
static uint16_t pad_mask[2];

/* A RAM do sistema depende do que o core emulou, como num core real: o
   frame (`frame_n`, 4 bytes) e a máscara das portas 0 e 1 (2 bytes cada),
   little endian, em WRAM[8..16]. Nada que dependa do ambiente 47 entra aqui:
   um frame headless deixa a mesma RAM que o ao vivo. Os gêmeos do harness de
   netplay comparam o hash desta RAM. */
static void mirror_to_wram(void) {
   for (unsigned i = 0; i < 4; i++)
      testcore_wram[8 + i] = (unsigned char)((frame_n >> (8 * i)) & 0xFF);
   for (unsigned p = 0; p < 2; p++) {
      testcore_wram[12 + 2 * p] = (unsigned char)(pad_mask[p] & 0xFF);
      testcore_wram[13 + 2 * p] = (unsigned char)(pad_mask[p] >> 8);
   }
}

RETRO_API void retro_run(void) {
   if (input_poll_cb)
      input_poll_cb();

   /* Opção `testcore_av`: `obedece` (padrão) pergunta o ambiente 47 e pula
      vídeo e áudio quando o frontend pede headless; `ignora` nunca pergunta e
      entrega vídeo e áudio em todo frame, como os cores que ignoram o ambiente
      47, e só os filtros do frontend seguram o frame headless. */
   bool ignore_av = false;
   if (env_cb) {
      struct retro_variable v = {"testcore_av", 0};
      ignore_av = env_cb(RETRO_ENVIRONMENT_GET_VARIABLE, &v) && v.value &&
                  strcmp(v.value, "ignora") == 0;
   }

   /* Espelha a resposta do ambiente 47 na SRAM[7] (3 = vídeo e áudio ligados,
      0 = headless); com os bits desligados o core não entrega vídeo nem áudio.
      No modo `ignora` (ou sem resposta do frontend) o core segue com 3. */
   int av = 3;
   if (!ignore_av && env_cb && !env_cb(RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE, &av))
      av = 3;
   testcore_sram[7] = (unsigned char)av;
   if ((av & 3) == 0) {
      uint32_t n = (uint32_t)testcore_sram[8] | ((uint32_t)testcore_sram[9] << 8) |
                   ((uint32_t)testcore_sram[10] << 16) | ((uint32_t)testcore_sram[11] << 24);
      n++;
      for (unsigned i = 0; i < 4; i++)
         testcore_sram[8 + i] = (unsigned char)((n >> (8 * i)) & 0xFF);
   }

   /* Espelha o valor atual da opção `testcore_mark` no SRAM[2] — deixa os
      testes verificarem o roundtrip de core options. */
   if (env_cb) {
      struct retro_variable v = {"testcore_mark", 0};
      if (env_cb(RETRO_ENVIRONMENT_GET_VARIABLE, &v) && v.value)
         testcore_sram[2] = (unsigned char)v.value[0];
   }

   pad_mask[0] = pad_mask[1] = 0;
   if (has_bitmasks && input_state_cb) {
      for (unsigned p = 0; p < 2; p++)
         pad_mask[p] = (uint16_t)input_state_cb(p, RETRO_DEVICE_JOYPAD, 0, RETRO_DEVICE_ID_JOYPAD_MASK);
      testcore_sram[4] = (unsigned char)(pad_mask[0] & 0xFF);
      testcore_sram[5] = (unsigned char)((pad_mask[0] >> 8) & 0xFF);
   }

   if (geometry_test && frame_n == 2 && env_cb) {
      struct retro_game_geometry g = {FB_W, FB_H, FB_W, FB_H, 2.0f};
      env_cb(RETRO_ENVIRONMENT_SET_GEOMETRY, &g);
   }

   if (hw_draw && hw_cb.get_proc_address && hw_cb.get_current_framebuffer) {
      tc_bind_fb_t bind = (tc_bind_fb_t)hw_cb.get_proc_address("glBindFramebuffer");
      tc_clear_color_t clear_color = (tc_clear_color_t)hw_cb.get_proc_address("glClearColor");
      tc_clear_t clear = (tc_clear_t)hw_cb.get_proc_address("glClear");
      if (bind && clear_color && clear) {
         bind(TESTCORE_GL_FRAMEBUFFER, (unsigned)hw_cb.get_current_framebuffer());
         clear_color(1.0f, 0.0f, 1.0f, 1.0f);
         clear(TESTCORE_GL_COLOR_BUFFER_BIT);
      }
      frame_n++;
      mirror_to_wram();
      if (video_cb)
         video_cb(RETRO_HW_FRAME_BUFFER_VALID, FB_W, FB_H, 0);
      return;
   }

   uint16_t color = (uint16_t)(frame_n * 111u + 1u);
   for (int i = 0; i < FB_W * FB_H; i++)
      fb[i] = color;
   frame_n++;
   mirror_to_wram();

   if (video_cb && (av & 1))
      video_cb(fb, FB_W, FB_H, FB_W * sizeof(uint16_t));

   int16_t silence[32] = {0};
   if (audio_batch_cb && (av & 2))
      audio_batch_cb(silence, 16); /* 16 frames estéreo */
   /* No modo `ignora`, também uma amostra avulsa: exercita o filtro do
      `audio_sample` do frontend, além do `audio_sample_batch`. */
   if (ignore_av && audio_sample_cb)
      audio_sample_cb(0, 0);
}

/* Save state "gordo": frame_n no comeco + preenchimento deterministico.
 * >512KB de proposito — exercita o caminho IPC de datagrama grande
 * (SNES real passa de 800KB), que ja truncou em silencio. */
#define TESTCORE_STATE_SIZE (4u * 1024u * 1024u)  /* > INLINE_MAX do core-ipc: exercita o caminho memfd */
RETRO_API size_t retro_serialize_size(void) { return TESTCORE_STATE_SIZE; }
RETRO_API bool retro_serialize(void *data, size_t size) {
   if (size < TESTCORE_STATE_SIZE)
      return false;
   unsigned char *p = (unsigned char *)data;
   memcpy(p, &frame_n, sizeof(frame_n));
   for (size_t i = sizeof(frame_n); i < TESTCORE_STATE_SIZE; i++)
      p[i] = (unsigned char)((i * 31u + frame_n) & 0xFF);
   return true;
}
RETRO_API bool retro_unserialize(const void *data, size_t size) {
   if (size < sizeof(frame_n))
      return false;
   memcpy(&frame_n, data, sizeof(frame_n));
   return true;
}
RETRO_API void retro_cheat_reset(void) {}
RETRO_API void retro_cheat_set(unsigned index, bool enabled, const char *code) {
   (void)index;
   (void)enabled;
   (void)code;
}
RETRO_API void *retro_get_memory_data(unsigned id) {
   if (id == 0 /* RETRO_MEMORY_SAVE_RAM */)
      return testcore_sram;
   if (id == 2 /* RETRO_MEMORY_SYSTEM_RAM */)
      return testcore_wram;
   return NULL;
}
RETRO_API size_t retro_get_memory_size(unsigned id) {
   if (id == 0 /* RETRO_MEMORY_SAVE_RAM */)
      return sizeof(testcore_sram);
   if (id == 2 /* RETRO_MEMORY_SYSTEM_RAM */)
      return sizeof(testcore_wram);
   return 0;
}
