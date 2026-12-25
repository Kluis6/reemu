import {
  Badge,
  Body1,
  Button,
  Caption1,
  DialogActions,
  DialogContent,
  DialogTitle,
  SearchBox,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import { CheckboxCheckedFilled, CheckboxUncheckedRegular } from '@fluentui/react-icons'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { CoreLead, CoreSystems } from '../../components/CoreSummary'
import { LoadingState } from '../../components/EmptyState'
import { installCoresInBackground } from '../../lib/installCores'
import { listCoreCatalog } from '../../lib/tauri'
import { useModalButtonStyles } from '../../styles/buttons'
import { useCoreRowStyles, useSettingsListStyles } from '../../styles/settingsList'

const useStyles = makeStyles({
  content: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
    // só a lista rola: o texto e a busca ficam fixos em cima, como em
    // Configurações › Núcleos
    overflowY: 'hidden',
    minHeight: 0,
  },
  muted: { color: tokens.colorNeutralForeground3, maxWidth: '720px' },
  toolbar: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalL,
  },
  search: { width: 'min(360px, 100%)' },
  selected: { marginLeft: 'auto', color: tokens.colorNeutralForeground3, flexShrink: 0 },
  // A lista de Configurações › Núcleos: linhas empilhadas. O padding com a
  // margem negativa abre espaço para o anel de foco (3 px afastado + 3 px),
  // que a rolagem do conteúdo cortava (`listFocusRoom`).
  list: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    flexGrow: 1,
    minHeight: 0,
    overflowY: 'auto',
    overscrollBehavior: 'contain',
    scrollbarGutter: 'stable',
    margin: '-6px',
    padding: '6px',
  },
  // A linha inteira é um botão só (um alvo para o A do controle): tira o
  // visual de botão do navegador e mantém o da linha da lista.
  rowButton: {
    border: 'none',
    width: '100%',
    textAlign: 'start',
    font: 'inherit',
    color: 'inherit',
    cursor: 'pointer',
    ':hover': { background: tokens.colorNeutralBackground2Hover },
  },
  // marcado: a borda na cor de destaque, como o avatar escolhido
  rowOn: { boxShadow: `inset 0 0 0 2px ${tokens.colorBrandStroke1}` },
  pick: {
    display: 'flex',
    justifyContent: 'flex-end',
    fontSize: '24px',
    color: tokens.colorNeutralForeground3,
  },
  pickOn: { color: tokens.colorBrandForeground1 },
})

/**
 * Passo "Escolha os núcleos" do onboarding: o catálogo inteiro na lista de
 * Configurações › Núcleos (mesmas linhas, `CoreSummary`), com busca local;
 * cada linha é um botão só, que marca ou desmarca. Marcar
 * não baixa; ao continuar, os marcados baixam em segundo plano
 * (`installCoresInBackground`) e o onboarding segue. Os já instalados
 * aparecem com o selo, sem ação. Opcional: sem nada marcado, "Pular por agora".
 */
export function OnboardingCores({ onBack, onNext }: { onBack: () => void; onNext: () => void }) {
  const { t } = useTranslation()
  const s = useStyles()
  const item = useSettingsListStyles()
  const coreRow = useCoreRowStyles()
  const btn = useModalButtonStyles()
  const qc = useQueryClient()
  const catalog = useQuery({ queryKey: ['core-catalog'], queryFn: listCoreCatalog, retry: false })
  const [filter, setFilter] = useState('')
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())

  const cores = useMemo(() => {
    const f = filter.trim().toLowerCase()
    return [...(catalog.data ?? [])]
      .filter((c) => !f || `${c.name} ${c.systems}`.toLowerCase().includes(f))
      .sort((a, b) => a.name.localeCompare(b.name))
  }, [catalog.data, filter])

  const toggle = (id: string) =>
    setPicked((cur) => {
      const next = new Set(cur)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })

  const next = () => {
    void installCoresInBackground([...picked], qc, t)
    onNext()
  }

  return (
    <>
      <DialogTitle>{t('onboarding.coresTitle')}</DialogTitle>
      <DialogContent className={s.content}>
        <Body1 className={s.muted}>{t('onboarding.coresText')}</Body1>
        <div className={s.toolbar}>
          <SearchBox
            appearance="filled-darker"
            data-local-search=""
            className={mergeClasses('reemu-no-ring reemu-list-search', s.search)}
            aria-label={t('cores.searchLabel')}
            placeholder={t('cores.filter')}
            value={filter}
            onChange={(_, d) => setFilter(d.value)}
          />
          <Caption1 className={s.selected} aria-live="polite">
            {t('onboarding.coresSelected', { count: picked.size })}
          </Caption1>
        </div>

        {catalog.isLoading ? (
          <LoadingState label={t('cores.loadingCatalog')} />
        ) : catalog.isError ? (
          <Body1>{t('cores.catalogUnavailable')}</Body1>
        ) : cores.length === 0 ? (
          <Caption1>{t('cores.noneFound')}</Caption1>
        ) : (
          <div className={s.list} data-nav-group role="group" aria-label={t('onboarding.coresTitle')}>
            {cores.map((c) => {
              const row = mergeClasses(item.row, coreRow.row)
              // instalado: só informa (nada a escolher), fora da navegação
              if (c.installed)
                return (
                  <div key={c.coreId} className={row}>
                    <CoreLead core={c} />
                    <CoreSystems systems={c.systems} />
                    <span className={s.pick}>
                      <Badge appearance="tint" color="success">
                        {t('onboarding.coreInstalled')}
                      </Badge>
                    </span>
                  </div>
                )
              const on = picked.has(c.coreId)
              return (
                <button
                  key={c.coreId}
                  type="button"
                  aria-pressed={on}
                  className={mergeClasses(row, s.rowButton, on && s.rowOn)}
                  onClick={() => toggle(c.coreId)}
                >
                  <CoreLead core={c} />
                  <CoreSystems systems={c.systems} />
                  <span className={mergeClasses(s.pick, on && s.pickOn)} aria-hidden>
                    {on ? <CheckboxCheckedFilled /> : <CheckboxUncheckedRegular />}
                  </span>
                </button>
              )
            })}
          </div>
        )}
      </DialogContent>
      <DialogActions>
        <Button appearance="secondary" size="large" className={btn.secondary} onClick={onBack}>
          {t('common.back')}
        </Button>
        <Button appearance="primary" size="large" onClick={next}>
          {picked.size > 0
            ? t('onboarding.coresDownload', { count: picked.size })
            : t('onboarding.skipForNow')}
        </Button>
      </DialogActions>
    </>
  )
}
