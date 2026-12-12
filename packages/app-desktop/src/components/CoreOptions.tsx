import {
  Button,
  Caption1,
  MessageBar,
  MessageBarBody,
  Spinner,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { ArrowResetRegular } from '@fluentui/react-icons'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { getCoreOptions, resetCoreOptions, setCoreOption } from '../lib/tauri'
import { errorToast } from '../lib/toast'
import { toggleValues } from '../lib/coreOptions'
import { widescreenActive, widescreenActiveAtCore, widescreenOption } from '../lib/widescreen'
import { useToastStore } from '../stores/useToastStore'
import { useTranslation } from 'react-i18next'
import { BlockGroup, SelectBlock, ToggleBlock } from './SettingBlock'

const useStyles = makeStyles({
  root: { display: 'flex', flexDirection: 'column', gap: tokens.spacingVerticalS },
  head: { display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px' },
  hint: { fontSize: tokens.fontSizeBase100, color: tokens.colorNeutralForeground3 },
})

// Values and labels from the hatariB core options for Atari machine and TOS.
const hatariBOptionLabels = new Map([
  ['hatarib_machine', new Map([
    ['0', 'ST'], ['1', 'Mega ST'], ['2', 'STE'], ['3', 'Mega STE'], ['4', 'TT'], ['5', 'Falcon'],
  ])],
  ['hatarib_tos', new Map([
    ['<tos.img>', 'system/tos.img'],
    ['<etos1024k>', 'EmuTOS 1024k'],
    ['<etos192uk>', 'EmuTOS 192uk'],
    ['<etos192us>', 'EmuTOS 192us'],
  ])],
])

/** Opção do ReEmu (não do core) que escolhe a API gráfica do Flycast e do
 * Dolphin; o backend a põe no topo da lista (`core_catalog::APP_RENDERER_OPTION`). */
const APP_RENDERER_OPTION = 'reemu_renderer'
const RENDERER_VALUES = ['default', 'opengl', 'vulkan', 'd3d11', 'd3d12'] as const
type RendererValue = (typeof RENDERER_VALUES)[number]
const isRendererValue = (v: string): v is RendererValue =>
  (RENDERER_VALUES as readonly string[]).includes(v)

/**
 * Opções de core **geradas do schema** que o próprio core declarou
 * (`retro_core_options*`). O schema só existe depois do core rodar uma vez.
 *
 * `romId`: edita só este jogo — os valores gravados ali vencem os valores por
 * core quando essa ROM está carregada. Sem ele, edita os valores do core; a
 * página do jogo não oferece isso (pedido do usuário, 2026-10-31), e o ajuste
 * por core vai para as Configurações.
 */
export function CoreOptions({ coreId, romId }: { coreId: string; romId?: string }) {
  const { t } = useTranslation()
  const styles = useStyles()
  const qc = useQueryClient()
  const push = useToastStore((s) => s.push)
  const scope = romId ? 'rom' : 'core'

  const key = ['core-options', coreId, romId ?? null] as const
  const opts = useQuery({
    queryKey: key,
    queryFn: () => getCoreOptions(coreId, romId),
    enabled: !!coreId,
    retry: false,
  })

  const change = useMutation({
    mutationFn: (v: { key: string; value: string }) =>
      setCoreOption(coreId, v.key, v.value, romId),
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
    onError: (e) => push(errorToast(e, 'applyCoreOption')),
  })
  const reset = useMutation({
    mutationFn: () => resetCoreOptions(coreId, romId),
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
    onError: (e) => push(errorToast(e, 'resetCoreOptions')),
  })

  // Widescreen 16:9 de verdade (o core desenha mais cena), num interruptor
  // com nome claro no lugar da opção crua do core; só aparece se o core a
  // declarar (`lib/widescreen.ts`).
  const wide = widescreenOption(coreId, opts.data)
  const toggleWide = useMutation({
    mutationFn: async (on: boolean) => {
      if (!wide) return
      // No jogo, desligar limpa o valor dele; se o core inteiro estiver
      // ligado, limpar não basta e o jogo grava o padrão.
      const off = romId
        ? wide.option.coreValue === wide.on ? wide.option.defaultValue : ''
        : wide.option.defaultValue
      await setCoreOption(coreId, wide.option.key, on ? wide.on : off, romId)
      // ligar tira o que se somaria a ela (ver `lib/widescreen.ts`)
      if (on)
        for (const c of wide.conflicts)
          await setCoreOption(coreId, c.key, c.defaultValue, romId)
    },
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
    onError: (e) => push(errorToast(e, 'applyCoreOption')),
  })

  if (!coreId) return null
  if (opts.isLoading) return <Spinner size="tiny" label={t('coreOptions.loading')} />
  if (!opts.data || opts.data.length === 0)
    // O core só informa as opções ao carregar um jogo; o ReEmu as guarda nessa hora.
    return romId ? (
      <Caption1>{t('coreOptions.none')}</Caption1>
    ) : (
      <MessageBar intent="info">
        <MessageBarBody>{t('coreOptions.notRunYet')}</MessageBarBody>
      </MessageBar>
    )

  return (
    <div className={styles.root}>
      <div className={styles.head}>
        <Caption1 className={styles.hint}>
          {scope === 'rom'
            ? t('coreOptions.romHint')
            : t('coreOptions.coreHint')}
        </Caption1>
        <Button
          appearance="subtle"
          icon={<ArrowResetRegular />}
          disabled={reset.isPending}
          onClick={() => reset.mutate()}
        >
          {t('coreOptions.reset')}
        </Button>
      </div>
      <BlockGroup>
        {wide && (
          <ToggleBlock
            label={t('game.image.widescreen')}
            description={t(
              wide.conflicts.length > 0 ? 'game.image.widescreenPatchHint' : 'game.image.widescreenHint',
            )}
            checked={romId ? widescreenActive(wide) : widescreenActiveAtCore(wide)}
            disabled={toggleWide.isPending}
            onChange={(on) => toggleWide.mutate(on)}
          />
        )}
        {opts.data.filter((o) => o.key !== wide?.option.key).map((o) => {
          const isRenderer = o.key === APP_RENDERER_OPTION
          const choiceLabel = (value: string) => {
            if (isRenderer && isRendererValue(value))
              return value === 'default'
                ? t('coreOptions.renderer.default', {
                    // A rota de sempre de cada core (`emu-session`).
                    api: coreId.startsWith('flycast') ? 'Vulkan' : 'OpenGL',
                  })
                : t(`coreOptions.renderer.${value}`)
            return hatariBOptionLabels.get(o.key)?.get(value) ?? value
          }
          const label = isRenderer ? t('coreOptions.renderer.label') : o.displayName
          // Só nas opções do core: no jogo também existe o "Padrão", um 3º estado.
          const toggle = romId ? null : toggleValues(o.choices)
          // "rom": mostra o override ("" = herda). "core": o valor por core,
          // ou o default do schema.
          const cur =
            scope === 'rom' ? (o.romValue ?? '') : (o.coreValue ?? o.defaultValue)
          if (toggle)
            return (
              <ToggleBlock
                key={o.key}
                label={label}
                checked={cur === toggle.on}
                disabled={change.isPending}
                onChange={(on) =>
                  change.mutate({ key: o.key, value: on ? toggle.on : toggle.off })
                }
              />
            )
          return (
            <SelectBlock
              key={o.key}
              label={label}
              value={cur}
              disabled={change.isPending}
              options={[
                ...(scope === 'rom'
                  ? [{ value: '', label: t('coreOptions.inherit', { value: choiceLabel(o.value) }) }]
                  : []),
                ...o.choices.map((c) => ({
                  value: c,
                  label: c === o.defaultValue && !isRenderer
                    ? t('coreOptions.default', { value: choiceLabel(c) })
                    : choiceLabel(c),
                })),
              ]}
              onChange={(value) => change.mutate({ key: o.key, value })}
            />
          )
        })}
      </BlockGroup>
    </div>
  )
}
