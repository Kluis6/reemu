import { describe, expect, it } from 'vitest'
import i18n from '../i18n'
import { describeError, errorText } from './errors'

describe('describeError', () => {
  it('usa o código do backend em vez de adivinhar pelo texto', () => {
    // o texto sozinho cairia na regra de arquivo, pelo "não encontrado"
    const e = { code: 'noCore', message: 'não encontrado em lugar nenhum: x' }
    const d = describeError(e, 'openGame')
    expect(d.fix).toBe('cores')
    expect(d.title).toMatch(/Não há um núcleo/)
    expect(d.technical).toBe(e.message)
  })

  it('download sem internet avisa, sem depender do texto do reqwest', () => {
    const d = describeError({ code: 'offline', message: 'download: falhou' }, 'downloadCore')
    expect(d.title).toMatch(/Sem conexão/)
  })

  it('outro PPSSPP aberto: diz para fechar o outro, sem botão de core', () => {
    const e = { code: 'emulatorAlreadyOpen', message: 'outro PPSSPP já está aberto neste computador' }
    const d = describeError(e, 'openGame')
    expect(d.title).toMatch(/Outro PPSSPP/)
    expect(d.hint).toMatch(/Feche/)
    expect(d.fix).toBeUndefined()
  })

  it('sem código, segue as regras de texto', () => {
    const d = describeError({ code: null, message: 'core-host não respondeu (timeout)' }, 'openGame')
    expect(d.title).toMatch(/travou ao abrir/)
  })

  it.each([
    // mensagens reais do reqwest / do sistema / do Rust do ReEmu
    ['error sending request for url (https://buildbot.libretro.com/x.zip)', /Sem conexão/, undefined],
    ['HTTP 404 Not Found', /não existe mais no servidor/, undefined],
    ['HTTP 429 Too Many Requests', /limitou as consultas/, undefined],
    ['ScreenScraper: 401 Unauthorized', /recusou o login/, 'metadata'],
    ['core exige HW render ainda não suportado: flycast: contexto GL: x', /placa de vídeo/, 'cores'],
    ['core-host: canal fechado (broken pipe)', /fechou inesperadamente/, 'cores'],
    ['core-host não respondeu (timeout)', /travou ao abrir/, 'cores'],
    ['core-host: o core encerrou inesperadamente ao carregar o jogo (signal: 11 (SIGSEGV))', /fechou inesperadamente/, 'cores'],
    ['operation timed out', /Sem conexão/, undefined],
    ['Firmware scph5501.bin missing', /BIOS/, 'bios'],
    ['nenhum core instalado pra megadrive', /Não há um núcleo/, 'cores'],
    ['No such file or directory (os error 2)', /não encontrado/, undefined],
    ['Permission denied (os error 13)', /Sem permissão/, undefined],
    ['Acesso negado. (os error 5)', /Sem permissão/, undefined],
    ['No space left on device (os error 28)', /disco está cheio/, undefined],
    ['save state incompatível: core diferente', /save state/, undefined],
    ['the signature verification failed', /verificação de segurança/, undefined],
  ])('%s', (raw, title, fix) => {
    const d = describeError(raw, 'openGame')
    expect(d.title).toMatch(title)
    expect(d.fix).toBe(fix)
    expect(d.technical).toBe(raw)
  })

  it('erro desconhecido diz o que falhou e mantém o texto técnico', () => {
    const d = describeError('algo estranho aconteceu', 'saveHotkey')
    expect(d.title).toBe('Não foi possível salvar o atalho')
    expect(d.technical).toBe('algo estranho aconteceu')
    expect(d.hint).toMatch(/relate/)
  })

  it('maps netplay codes to their rules', () => {
    for (const code of [
      'invitee_busy',
      'expired',
      'rom_missing',
      'core_missing',
      'unverified_core',
    ] as const) {
      expect(describeError(code, 'netplay').title).toBe(
        i18n.t(`netplay.errors.${code}`),
      )
    }
    expect(describeError('core_missing', 'netplay').fix).toBe('cores')
  })
})

describe('errorText', () => {
  it('aceita Error, string e objeto', () => {
    expect(errorText(new Error('x'))).toBe('x')
    expect(errorText('y')).toBe('y')
    expect(errorText({ message: 'z' })).toBe('z')
  })
})

describe('describeError em outro idioma', () => {
  it('título e dica seguem o idioma ativo; o texto técnico não muda', async () => {
    await i18n.changeLanguage('en')
    const d = describeError('HTTP 429 Too Many Requests', 'fetchMetadata')
    expect(d.title).toBe('The server is limiting requests for now')
    expect(d.technical).toBe('HTTP 429 Too Many Requests')
    await i18n.changeLanguage('es')
    expect(describeError('algo raro', 'saveHotkey').title).toBe('No se pudo guardar el atajo')
    await i18n.changeLanguage('pt-BR')
  })
})

describe('describeError, partidas marcadas', () => {
  it.each([
    ['game_unresolved', /ainda não identificou este jogo/],
    ['not_friend', /Gamers conectados/],
    ['party_mismatch', /mudou ou já terminou/],
    ['member_limit', /participa de partidas demais/],
    ['bad_state', /já mudou/],
    ['already_member', /já está nessa partida/],
    ['account_muted', /silenciada/],
    ['party_not_found', /não encontrada/],
    ['venue_locked', /dois jogadores/],
  ])('%s tem texto proprio', (code, title) => {
    const d = describeError(new Error(code), 'openGame')
    expect(d.title).toMatch(title)
    expect(d.technical).toBe(code)
  })

  it('game_unresolved leva a escolher o jogo no catálogo, não a abrir o jogo', () => {
    // Abrir o jogo não preenche o gameUuid; escolher no catálogo, sim.
    const d = describeError('game_unresolved', 'party')
    expect(d.hint).toContain(`${i18n.t('game.info')} › ${i18n.t('catalog.pick.button')}`)
    expect(`${d.title} ${d.hint}`).not.toMatch(/abr(a|ir) o jogo/i)
  })
})
