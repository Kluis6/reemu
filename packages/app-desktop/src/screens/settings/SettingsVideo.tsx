import {
  Body1,
  Button,
  Caption1,
  makeStyles,
  mergeClasses,
  tokens,
  Subtitle2,
  Card,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Tooltip,
} from '@fluentui/react-components'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useMemo, useRef, useState } from 'react'
import { BezelLibrary } from '../../components/BezelLibrary'
import { LoadingState } from '../../components/EmptyState'
import { MultiSelectBlock, SelectBlock } from '../../components/SettingBlock'
import { ShaderParams } from '../../components/ShaderParams'
import { ShaderPreview } from '../../components/ShaderPreview'
import * as M from '../../styles/metrics'
import { TOOLTIP_POSITION } from '../../lib/tooltip'
import { DIALOG_FADE_ONLY, usePanelSlideStyles } from '../../lib/motion'
import { useModalButtonStyles } from '../../styles/buttons'
import { errorToast, sysToast, shaderIssueToast } from '../../lib/toast'
import {
  clearDecorations,
  getShaderAssignments,
  getShaderInfo,
  getShaderParams,
  importDecorationPack,
  listRoms,
  pickFolder,
  setShader,
  type ShaderScope,
} from '../../lib/tauri'
import { knownPlatforms, platformLabel } from '../../lib/platform'
import { useToastStore } from '../../stores/useToastStore'
import { curatedText } from '../../lib/backendText'
import { useTranslation } from 'react-i18next'
import { SettingsHubCards } from './SettingsHome'
import {
  ArrowLeftRegular,
  FrameRegular,
  SparkleRegular,
  ArrowResetRegular,
} from '@fluentui/react-icons'
import { ShaderPicker, ShaderPresetList } from '../../components/ShaderPicker'
import {
  SavePresetActions,
  isUserPreset,
  useUserShaderPresets,
} from '../../components/UserShaderPresets'

// Presets embutidos com nome/descrição traduzidos (`video.presets.<id>`).
const BUILTIN = ['plain', 'crt', 'lcd'] as const
type Builtin = (typeof BUILTIN)[number]
const isBuiltin = (n: string): n is Builtin => (BUILTIN as readonly string[]).includes(n)

// Importar pack de molduras de uma pasta e remover os bezels: escondidos por
// ora (pedido do usuário); a importação ficou no backlog (TASKS.md ›
// Funcionalidades).
const SHOW_BEZEL_PACK_TOOLS = false

// Dica "Shader padrão pra todos os jogos…": escondida por ora a pedido do dono
// do projeto (2026-12-19). O seletor "Aplicar em" foi pra baixo da prévia.
const SHOW_SHADER_HINT = false

// "Aplicar em" e "Plataforma" abaixo da prévia: escondidos a pedido do dono do
// projeto (2026-12-20), para a imagem ocupar a largura da coluna. No lugar
// deles fica o botão "Aplicar" (barra da prévia), que abre os dois num modal.
const SHOW_SCOPE_UNDER_PREVIEW = false

const useStyles = makeStyles({
  // Página de Shaders na altura útil do card (o SettingsLayout dá a altura).
  // A área das colunas é um container de tamanho, pra coluna da prévia
  // calcular a largura pela altura que sobra.
  // O card reserva embaixo o espaço da barra de dicas do controle; a página
  // de Shaders usa essa área (a margem negativa a devolve), e lista e prévia
  // descem até a margem de baixo do card, a mesma das laterais.
  fill: {
    height: `calc(100% + ${M.PAGE_PAD_B - M.SAFE_Y}px)`,
    marginBottom: `-${M.PAGE_PAD_B - M.SAFE_Y}px`,
    [M.STACK_SHADERS]: { height: 'auto', marginBottom: 0 },
  },
  columnsBox: {
    flexGrow: 1,
    minHeight: '200px',
    containerType: 'size',
    [M.STACK_SHADERS]: { containerType: 'normal' },
  },
  // Opções na 1ª coluna, prévia na 2ª, na altura inteira do card: a lista
  // rola por dentro e a prévia cobre o espaço que sobra (pedido do usuário).
  columns: {
    display: 'grid',
    height: '100%',
    gridTemplateColumns: 'minmax(320px, 5fr) minmax(0, 6fr)',
    gridTemplateRows: 'minmax(0, 1fr)',
    columnGap: '48px',
    [M.STACK_SHADERS]: {
      height: 'auto',
      gridTemplateColumns: 'minmax(0, 1fr)',
      gridTemplateRows: 'clamp(210px, 65vh, 400px) auto',
      rowGap: tokens.spacingVerticalL,
    },
  },
  // A altura da linha é a da prévia: as opções não contam (`contain: size`)
  // e esticam até ela, com a lista rolando dentro — terminam junto com a
  // imagem mesmo quando ela é limitada pela largura (tela 4:3).
  options: {
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
    minWidth: 0,
    contain: 'size',
  },
  swap: {
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
    flexGrow: 1,
    minHeight: 0,
  },
  // 24 até os parâmetros (8 do `gap` + 16)
  panelHead: { display: 'flex', alignItems: 'center', gap: '8px', marginBottom: '16px' },
  panelTitle: { display: 'flex', flexDirection: 'column', minWidth: 0 },
  panelSub: { color: tokens.colorNeutralForeground3 },
  // Parâmetros num card que desce até o fim da prévia; com muitos, rolam
  // dentro dele com o scrollbar fino do app.
  // sem sombra (pedido do usuário): o card se destaca só pelo fundo
  paramsCard: { padding: 0, flexGrow: 1, minHeight: 0, boxShadow: 'none' },
  paramsScroll: {
    flexGrow: 1,
    minHeight: 0,
    overflowY: 'auto',
    padding: tokens.spacingHorizontalM,
  },
  scopeBar: {
    display: 'flex',
    flexWrap: 'wrap',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
  },
  scopeSelect: {
    flex: '1 1 220px',
    maxWidth: '340px',
  },
  // Abaixo da prévia: duas metades fixas, na altura do `footer` da prévia.
  // "Aplicar em" fica sempre na 1ª, já no tamanho que tem com a plataforma
  // escolhida (pedido do dono do projeto, 2026-12-19); a 2ª recebe a
  // plataforma e o botão de voltar ao padrão.
  scopeBarFooter: {
    display: 'grid',
    gridTemplateColumns: 'minmax(0, 1fr) minmax(0, 1fr)',
    columnGap: tokens.spacingHorizontalM,
    alignItems: 'stretch',
    flexGrow: 1,
    minWidth: 0,
  },
  scopePlatformCell: {
    display: 'flex',
    alignItems: 'stretch',
    columnGap: tokens.spacingHorizontalS,
    minWidth: 0,
  },
  // Valor numa linha só, cortado com reticências quando falta largura (o nome
  // inteiro continua no `aria-label` do seletor). Fundo `Surface3` (o card é
  // `Surface1`): o preenchimento de 8% do bloco sumia sobre o card em alguns
  // temas (docs/design/console-hub-ux.md: elementos internos sobem para
  // `Surface2`/`Surface3`).
  scopeSelectFooter: {
    flex: '1 1 0',
    minWidth: 0,
    maxWidth: 'none',
    backgroundColor: 'var(--reemuSurface3)',
    ':hover': { backgroundColor: 'var(--reemuSurface3Hover)' },
    ':hover:active': { backgroundColor: 'var(--reemuSurface3Pressed)' },
    '& .fui-Text': { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' },
  },
  // Desabilitado: o mesmo fundo, sem reação ao mouse, e texto e chevron apagados.
  scopeSelectDisabled: {
    cursor: 'not-allowed',
    ':hover': { backgroundColor: 'var(--reemuSurface3)' },
    ':hover:active': { backgroundColor: 'var(--reemuSurface3)' },
    '& .fui-Text, & svg': { color: tokens.colorNeutralForegroundDisabled },
  },
  // Só o ícone (o nome vem da dica), no mesmo fundo e altura dos seletores.
  // Modal "Onde aplicar o shader": um seletor por linha, na largura do modal.
  scopeDialogStack: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalM,
  },
  // `height: auto`: o bloco tem `height: 100%` e, numa coluna, crescia até 108 px.
  scopeSelectDialog: { flex: 'none', maxWidth: 'none', width: '100%', height: 'auto', minHeight: '52px' },
  scopeResetIcon: {
    flexShrink: 0,
    height: 'auto',
    minWidth: '52px',
    backgroundColor: 'var(--reemuSurface3)',
    ':hover': { backgroundColor: 'var(--reemuSurface3Hover)' },
    ':hover:active': { backgroundColor: 'var(--reemuSurface3Pressed)' },
  },
})

type VideoSection = 'shaders' | 'molduras'

/**
 * Configurações › Aparência › Decorações. Sem `section`, exibe os cards
 * que levam às páginas de Proporção da imagem, Shaders e Molduras.
 */
export function SettingsVideo({ section }: { section?: VideoSection }) {
  const { t } = useTranslation()
  const presetTitle = (n: string) => (isBuiltin(n) ? t(`video.presets.${n}.title`) : n)
  const qc = useQueryClient()
  const push = useToastStore((s) => s.push)
  const st = useStyles()
  const slide = usePanelSlideStyles()
  const btn = useModalButtonStyles()
  const [scopeDialogOpen, setScopeDialogOpen] = useState(false)
  // Ao abrir o modal, o foco fica no próprio painel, sem anel em "Aplicar em"
  // (pedido do dono do projeto, 2026-12-20). O Fluent Dialog põe o foco no 1º
  // focável (`useFocusFirstElement`, @fluentui/react-dialog 9.18); um quadro
  // depois ele passa para o painel (`tabIndex=-1`), como o padrão de diálogo
  // modal do WAI-ARIA APG prevê. O 1º Tab/controle segue para "Aplicar em".
  const scopeSurfaceRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!scopeDialogOpen) return
    const frame = requestAnimationFrame(() =>
      scopeSurfaceRef.current?.focus({ preventScroll: true }),
    )
    return () => cancelAnimationFrame(frame)
  }, [scopeDialogOpen])
  // muda a cada parâmetro gravado → refaz a prévia do shader
  const [paramsRev, setParamsRev] = useState(0)
  const [shaderScope, setShaderScope] = useState<'default' | 'system'>('default')
  // Plataformas do escopo "Plataforma específica": várias de uma vez (pedido do
  // dono do projeto, 2026-12-20). A 1ª (na ordem da lista) é a que a página
  // mostra: prévia, ajustes e shader marcado na lista.
  const [shaderSystemIds, setShaderSystemIds] = useState<string[]>([])
  const shaderSystemId = shaderSystemIds[0] ?? ''

  const { data, isLoading, isError } = useQuery({
    queryKey: ['shader-info'],
    queryFn: getShaderInfo,
    enabled: section === 'shaders',
    retry: false,
  })
  // Parâmetros do shader ativo — mesma chave do `ShaderParams` (scope
  // default), então a gaveta abre já com os dados.
  const params = useQuery({
    queryKey: ['shader-params', 'default', null, null, data?.active ?? null],
    queryFn: () => getShaderParams('default'),
    enabled: section === 'shaders' && shaderScope === 'default' && !!data?.gpu,
    retry: false,
  })
  const assignments = useQuery({
    queryKey: ['shader-assignments'],
    queryFn: getShaderAssignments,
    enabled: section === 'shaders',
    retry: false,
  })
  const roms = useQuery({
    queryKey: ['roms'],
    queryFn: listRoms,
    enabled: section === 'shaders' && shaderScope === 'system',
    retry: false,
  })
  const systemParams = useQuery({
    queryKey: [
      'shader-params',
      'system',
      null,
      shaderSystemId || 'snes',
      assignments.data?.atDefault ?? data?.active ?? null,
      assignments.data?.systems[shaderSystemId || 'snes'] ?? '',
    ],
    queryFn: () => getShaderParams('system' as ShaderScope, undefined, shaderSystemId || 'snes'),
    enabled: section === 'shaders' && shaderScope === 'system' && !!data?.gpu,
    retry: false,
  })
  const activeParams = shaderScope === 'system' ? systemParams : params
  const systemShaders = assignments.data?.systems ?? {}
  const platforms = useMemo(
    () => knownPlatforms().filter(([id]) => id !== 'disc' || id in systemShaders),
    [systemShaders],
  )
  const activeSystemId = useMemo(() => {
    if (shaderSystemId) return shaderSystemId
    const overridden = Object.keys(systemShaders).sort((a, b) =>
      platformLabel(a).localeCompare(platformLabel(b)),
    )
    if (overridden.length > 0) return overridden[0]
    const fromLibrary = roms.data?.[0]?.systemId
    if (fromLibrary && platforms.some(([id]) => id === fromLibrary)) return fromLibrary
    return platforms[0]?.[0] ?? 'snes'
  }, [shaderSystemId, systemShaders, roms.data, platforms])

  useEffect(() => {
    if (shaderScope === 'system' && !shaderSystemId && activeSystemId) {
      setShaderSystemIds([activeSystemId])
    }
  }, [shaderScope, shaderSystemId, activeSystemId])
  const activeSystemIds = shaderSystemIds.length > 0 ? shaderSystemIds : [activeSystemId]
  const multiSystem = shaderScope === 'system' && activeSystemIds.length > 1
  // Com várias plataformas, a lista marca o shader só se todas usam o mesmo.
  const commonSystemShader = activeSystemIds.every(
    (id) => (systemShaders[id] ?? '') === (systemShaders[activeSystemIds[0]] ?? ''),
  )
    ? (systemShaders[activeSystemIds[0]] ?? '')
    : ''
  const anySystemOverride = activeSystemIds.some((id) => (systemShaders[id] ?? '') !== '')

  const defaultShader = assignments.data
    ? (assignments.data.atDefault ?? 'plain')
    : (data?.active ?? 'plain')
  const selectedShader =
    shaderScope === 'default' ? defaultShader : commonSystemShader
  const resolvedShader =
    shaderScope === 'default' ? defaultShader : (selectedShader || defaultShader)
  const hasParams =
    (shaderScope === 'default' || selectedShader !== '') && (activeParams.data?.length ?? 0) > 0
  const [paramsOpen, setParamsOpen] = useState(false)
  // Direção do deslize ao trocar lista ↔ ajustes (nada no 1º render).
  const [swapDir, setSwapDir] = useState<'fwd' | 'back' | null>(null)
  const backRef = useRef<HTMLButtonElement>(null)
  const openParams = (open: boolean) => {
    setSwapDir(open ? 'fwd' : 'back')
    setParamsOpen(open)
  }
  // Ao abrir os ajustes, o foco vai pro "voltar" (controle/teclado seguem
  // dali); ao voltar, a lista recebe o foco de novo pelo próprio card.
  useEffect(() => {
    if (paramsOpen) backRef.current?.focus()
  }, [paramsOpen])

  const userPresets = useUserShaderPresets(section === 'shaders')
  const shaderLabel = (name: string) => {
    if (isUserPreset(name)) return userPresets.data?.find((p) => p.id === name)?.name ?? name
    const c = data?.curated.find((x) => x.id === name)
    const curated = c && curatedText(t, c.id, 'label', c.label)
    const base = name.split(/[/\\]/).pop() ?? name
    return isBuiltin(name) ? presetTitle(name) : (curated ?? base)
  }

  const pick = useMutation({
    // Uma plataforma por vez: cada chamada grava a configuração inteira.
    mutationFn: async (name: string) => {
      if (shaderScope !== 'system') return setShader(name, shaderScope)
      let issue: Awaited<ReturnType<typeof setShader>> = null
      for (const id of activeSystemIds) {
        issue = (await setShader(name, shaderScope, undefined, id)) ?? issue
      }
      return issue
    },
    onSuccess: (issue, name) => {
      void qc.invalidateQueries({ queryKey: ['shader-assignments'] })
      void qc.invalidateQueries({ queryKey: ['shader-info'] })
      void qc.invalidateQueries({ queryKey: ['shader-params'] })
      if (shaderScope === 'system') {
        const platform = activeSystemIds.map(platformLabel).join(', ')
        if (!name) {
          push(sysToast(t('video.platformShaderInherited', { platform }), 'Success'))
          return
        }
        const label = shaderLabel(name)
        push(sysToast(t('video.platformShaderSet', { platform, name: label }), 'Success'))
        if (issue) push(shaderIssueToast(t(`video.shaderIssue.${issue}`, { name: label })))
      } else {
        const label = shaderLabel(name)
        push(sysToast(t('video.defaultShader', { name: label }), 'Success'))
        // preset com problema conhecido na GPU (gpu/known_issues.txt)
        if (issue) push(shaderIssueToast(t(`video.shaderIssue.${issue}`, { name: label })))
      }
    },
    onError: (e) =>
      push(
        errorToast(
          e,
          shaderScope === 'system' ? 'changePlatformShader' : 'changeDefaultShader',
        ),
      ),
  })

  const deco = useMutation({
    mutationFn: (path: string) => importDecorationPack(path),
    onSuccess: (n) =>
      push(sysToast(t('video.bezelsImported', { count: n }), 'Success')),
    onError: (e) => push(errorToast(e, 'importBezels')),
  })
  const decoClear = useMutation({
    mutationFn: () => clearDecorations(),
    onSuccess: () => push(sysToast(t('video.bezelsRemoved'), 'Success')),
    onError: (e) => push(errorToast(e, 'clearBezels')),
  })

  if (!section)
    return (
      <SettingsHubCards
        label={t('settings.tabs.video')}
        items={[
          {
            to: 'shaders',
            icon: <SparkleRegular />,
            title: t('video.tabShaders'),
            description: t('video.shadersDesc'),
          },
          {
            to: 'molduras',
            icon: <FrameRegular />,
            title: t('video.tabBezels'),
            description: t('video.bezelsDesc'),
          },
        ]}
      />
    )

  if (section === 'molduras')
    return (
      <BezelLibrary
        tools={SHOW_BEZEL_PACK_TOOLS && (
          <div style={{ display: 'flex', gap: 8 }}>
            <Button
              disabled={deco.isPending}
              onClick={async () => {
                const p = await pickFolder(t('dialogs.pickBezelFolder'))
                if (p) deco.mutate(p)
              }}
            >
              {t('video.importBezels')}
            </Button>
            <Button
              appearance="subtle"
              disabled={decoClear.isPending}
              onClick={() => decoClear.mutate()}
            >
              {t('video.removeBezels')}
            </Button>
          </div>
        )}
      />
    )

  if (isLoading) return <LoadingState />
  if (isError || !data) return <Body1>{t('video.unavailable')}</Body1>

  // Presets embutidos (plain/CRT/LCD) + curados (xBR/ScaleFX/…) — parte da
  // aba "Shaders", mas também mostrado (desabilitado) sem GPU, só pra
  // informar o que existiria.
  const activeCurated = data.curated.find((c) => c.id === data.active)
  const activeName = shaderLabel(resolvedShader)
  void activeCurated
  const inheritHint = shaderScope === 'system' ? t('video.shaderInheritDefault') : undefined
  // Abre os ajustes do shader escolhido neste escopo (só quando não está herdando).
  // Ajustes são por plataforma: com várias marcadas, ficam fora (não verificado
  // com o dono do projeto qual delas editar).
  const settingsFor = (id: string) =>
    id !== '' && id === selectedShader && hasParams && !multiSystem
      ? () => openParams(true)
      : undefined
  const presetPicker = (
    <ShaderPresetList
      info={data}
      selected={selectedShader}
      busy={pick.isPending}
      onPick={(n) => pick.mutate(n)}
      inherit={inheritHint}
      settingsFor={settingsFor}
    />
  )
  const resetToDefault = () => {
    setParamsOpen(false)
    pick.mutate('')
  }
  const platformSelect = (inFooter: boolean, disabled = false) => (
    <MultiSelectBlock
      compact
      disabled={disabled}
      className={mergeClasses(
        st.scopeSelect,
        inFooter && st.scopeSelectFooter,
        disabled && st.scopeSelectDisabled,
      )}
      label={t('video.platforms')}
      values={activeSystemIds}
      options={platforms.map(([id, label]) => ({
        value: id,
        label: systemShaders[id] ? `${label} (${shaderLabel(systemShaders[id])})` : label,
      }))}
      onChange={(v) => {
        setShaderSystemIds(v)
        setParamsOpen(false)
      }}
    />
  )
  const scopeControls = (inFooter: boolean) => (
    <div className={mergeClasses(st.scopeBar, inFooter && st.scopeBarFooter)}>
      <SelectBlock
        compact
        className={mergeClasses(st.scopeSelect, inFooter && st.scopeSelectFooter)}
        label={t('video.shaderScopeLabel')}
        value={shaderScope}
        options={[
          { value: 'default', label: t('video.scopeDefault') },
          { value: 'system', label: t('video.scopePlatform') },
        ]}
        onChange={(v) => {
          setShaderScope(v as 'default' | 'system')
          setParamsOpen(false)
        }}
      />
      {inFooter ? (
        // Abaixo da prévia a plataforma aparece sempre, desabilitada enquanto
        // o escopo é "Todos os jogos" (pedido do dono do projeto, 2026-12-19).
        <div className={st.scopePlatformCell}>
          {platformSelect(true, shaderScope !== 'system')}
          {shaderScope === 'system' && anySystemOverride && (
            <Tooltip
              content={t('video.resetToDefault')}
              relationship="label"
              positioning={TOOLTIP_POSITION}
            >
              <Button
                className={st.scopeResetIcon}
                appearance="subtle"
                icon={<ArrowResetRegular />}
                disabled={pick.isPending}
                onClick={resetToDefault}
              />
            </Tooltip>
          )}
        </div>
      ) : shaderScope === 'system' && (
        <>
          {platformSelect(false)}
          {anySystemOverride && (
            <Button
              appearance="subtle"
              icon={<ArrowResetRegular />}
              disabled={pick.isPending}
              onClick={resetToDefault}
            >
              {t('video.resetToDefault')}
            </Button>
          )}
        </>
      )}
    </div>
  )

  // Modal centralizado com "Aplicar em" e "Plataforma" (pedido do dono do projeto,
  // 2026-12-20). Mudam na hora, como abaixo da prévia: o rodapé só tem "Fechar"
  // (Fluent 2, Dialog: um título que diz o assunto e ações curtas no rodapé).
  const scopeDialog = (
    <Dialog
      open={scopeDialogOpen}
      onOpenChange={(_, d) => setScopeDialogOpen(d.open)}
      surfaceMotion={DIALOG_FADE_ONLY}
    >
      <DialogSurface ref={scopeSurfaceRef} tabIndex={-1} className="reemu-quiet-focus">
        <DialogBody>
          <DialogTitle>{t('video.applyDialogTitle')}</DialogTitle>
          <DialogContent className={st.scopeDialogStack}>
            <SelectBlock
              compact
              className={st.scopeSelectDialog}
              label={t('video.shaderScopeLabel')}
              value={shaderScope}
              options={[
                { value: 'default', label: t('video.scopeDefault') },
                { value: 'system', label: t('video.scopePlatform') },
              ]}
              onChange={(v) => {
                setShaderScope(v as 'default' | 'system')
                setParamsOpen(false)
              }}
            />
            {/* Plataforma sempre visível, desabilitada fora de "Plataforma
                específica". Abre o card em grade do filtro de plataforma da
                Biblioteca, sem a contagem (pedido do dono do projeto, 2026-12-20). */}
            <MultiSelectBlock
              compact
              grid
              disabled={shaderScope !== 'system'}
              className={mergeClasses(
                st.scopeSelectDialog,
                shaderScope !== 'system' && st.scopeSelectDisabled,
              )}
              label={t('video.platforms')}
              values={activeSystemIds}
              options={platforms.map(([id, label]) => ({ value: id, label }))}
              onChange={(v) => {
                setShaderSystemIds(v)
                setParamsOpen(false)
              }}
            />
          </DialogContent>
          <DialogActions>
            <Button
              appearance="secondary"
              className={mergeClasses(btn.panel, btn.secondary)}
              onClick={() => setScopeDialogOpen(false)}
            >
              {t('common.close')}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )

  return (
    <div
      className={st.fill}
      style={{
        display: 'flex',
        flexDirection: 'column',
        gap: 14,
        maxWidth: !data.gpu ? 460 : 'none',
      }}
    >
      {!data.gpu && <Caption1>{t('video.noGpu')}</Caption1>}
      {SHOW_SHADER_HINT && data.gpu && <Caption1>{t('video.gpuHint')}</Caption1>}
      {!data.gpu && scopeControls(false)}

      {!data.gpu && presetPicker}

      {data.gpu && (
        <div className={st.columnsBox}>
          <div className={st.columns}>
            <div className={st.options}>
              {/* Lista ou ajustes do shader ativo, no mesmo lugar (como uma
                  subpágina: "voltar" em cima). Desliza pro lado ao trocar. */}
              <div
                key={paramsOpen ? 'params' : 'list'}
                className={mergeClasses(
                  st.swap,
                  slide.transition,
                  swapDir === 'fwd' && slide.forward,
                  swapDir === 'back' && slide.backward,
                )}
              >
                {paramsOpen && hasParams ? (
                  <>
                    <div className={st.panelHead}>
                      <Button
                        ref={backRef}
                        appearance="subtle"
                        icon={<ArrowLeftRegular />}
                        aria-label={t('video.backToShaders')}
                        onClick={() => openParams(false)}
                      />
                      <div className={st.panelTitle}>
                        <Subtitle2>{t('video.shaderSettings')}</Subtitle2>
                        <Caption1 className={st.panelSub}>{activeName}</Caption1>
                      </div>
                    </div>
                    <Card className={st.paramsCard} appearance="filled-alternative">
                      <div className={st.paramsScroll}>
                        <ShaderParams
                          scope={shaderScope}
                          systemId={shaderScope === 'system' ? activeSystemId : undefined}
                          reloadKey={`${shaderScope}:${activeSystemId}:${selectedShader}`}
                          onChanged={() => setParamsRev((n) => n + 1)}
                        />
                      </div>
                    </Card>
                    <SavePresetActions
                      info={data}
                      scope={shaderScope}
                      systemId={shaderScope === 'system' ? activeSystemId : undefined}
                      selected={selectedShader}
                      baseLabel={activeName}
                    />
                  </>
                ) : (
                  <ShaderPicker
                    info={data}
                    selected={selectedShader}
                    busy={pick.isPending}
                    onPick={(n) => pick.mutate(n)}
                    inherit={inheritHint}
                    settingsFor={settingsFor}
                    fill
                  />
                )}
              </div>
            </div>
            <ShaderPreview
              reloadKey={`${shaderScope}:${shaderScope === 'system' ? activeSystemId : ''}:${resolvedShader}:${activeParams.dataUpdatedAt}#${paramsRev}`}
              fill
              activeLabel={activeName}
              footer={SHOW_SCOPE_UNDER_PREVIEW ? scopeControls(true) : undefined}
              // "Aplicar" na barra, à direita depois do "Shader ligado" (pedido
              // do dono do projeto, 2026-12-20); abre o modal de escopo.
              barAction={
                SHOW_SCOPE_UNDER_PREVIEW ? undefined : (
                  <Button appearance="primary" onClick={() => setScopeDialogOpen(true)}>
                    {t('video.applyButton')}
                  </Button>
                )
              }
            />
            {scopeDialog}
          </div>
        </div>
      )}
    </div>
  )
}
