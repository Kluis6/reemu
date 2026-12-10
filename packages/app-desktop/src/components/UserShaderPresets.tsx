import {
  Body1,
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
  Menu,
  MenuDivider,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Textarea,
  Tooltip,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowDownloadRegular,
  ArrowUploadRegular,
  CopyRegular,
  DeleteRegular,
  MoreHorizontalRegular,
  RenameRegular,
  SaveRegular,
} from '@fluentui/react-icons'
import { useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { curatedText, presetTitle } from '../lib/backendText'
import { DIALOG_FADE_ONLY } from '../lib/motion'
import { errorToast, sysToast } from '../lib/toast'
import {
  deleteUserShaderPreset,
  duplicateUserShaderPreset,
  exportUserShaderPreset,
  getShaderParams,
  importUserShaderPreset,
  listUserShaderPresets,
  pickFolder,
  pickSlangp,
  renameUserShaderPreset,
  saveUserShaderPreset,
  updateUserShaderPreset,
  type ShaderInfo,
  type ShaderScope,
  type UserShaderPreset,
} from '../lib/tauri'
import { TOOLTIP_POSITION } from '../lib/tooltip'
import { useToastStore } from '../stores/useToastStore'
import { useModalButtonStyles } from '../styles/buttons'
import { ShaderCard } from './ShaderCard'

/** Presets de shader do usuário (docs/ai-context/31-presets-de-shader.md):
 *  o id é `user:<id>`, o mesmo valor que `setShader` aceita. */
export const isUserPreset = (id: string) => id.startsWith('user:')

const PRESETS_KEY = ['shader-user-presets'] as const

export function useUserShaderPresets(enabled = true) {
  return useQuery({ queryKey: PRESETS_KEY, queryFn: listUserShaderPresets, enabled, retry: false })
}

/** O que muda quando um preset muda: a lista, o que cada escopo usa e os
 *  parâmetros mostrados. */
function invalidateShaders(qc: QueryClient) {
  for (const queryKey of [
    PRESETS_KEY,
    ['shader-assignments'],
    ['rom-shader'],
    ['shader-params'],
    ['shader-info'],
  ]) {
    void qc.invalidateQueries({ queryKey })
  }
}

/** Nome mostrado de um shader: embutido, curado, preset do usuário ou o
 *  arquivo `.slangp`. */
export function useShaderLabel(info?: ShaderInfo) {
  const { t } = useTranslation()
  const presets = useUserShaderPresets()
  return (source: string) => {
    if (isUserPreset(source)) {
      return presets.data?.find((p) => p.id === source)?.name ?? source
    }
    const curated = info?.curated.find((c) => c.id === source)
    if (curated) return curatedText(t, curated.id, 'label', curated.label)
    if (info?.available.includes(source)) return presetTitle(t, source)
    const base = source.split(/[/\\]/).pop() ?? source
    return base.replace(/\.slangp$/i, '')
  }
}

const useStyles = makeStyles({
  content: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  surface: { maxWidth: '520px', width: 'calc(100vw - 32px)' },
  muted: { color: tokens.colorNeutralForeground3 },
  bar: {
    display: 'flex',
    flexWrap: 'wrap',
    flexShrink: 0,
    gap: tokens.spacingHorizontalS,
    marginTop: tokens.spacingVerticalM,
  },
  empty: { color: tokens.colorNeutralForeground3, padding: `${tokens.spacingVerticalS} 0` },
})

/** Nome (e descrição) de um preset: salvar, renomear ou duplicar. */
function PresetNameDialog({
  title,
  initialName,
  initialDescription,
  withDescription,
  info,
  taken,
  busy,
  onSubmit,
  onClose,
}: {
  title: string
  initialName: string
  initialDescription?: string
  withDescription: boolean
  /** Linha de contexto (o shader-base e os ajustes). */
  info?: string
  /** O nome já é de outro preset? */
  taken: (name: string) => boolean
  busy: boolean
  onSubmit: (name: string, description: string) => void
  onClose: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const [name, setName] = useState(initialName)
  const [description, setDescription] = useState(initialDescription ?? '')
  const [touched, setTouched] = useState(false)
  const trimmed = name.trim()
  const error = !trimmed
    ? t('shaders.userPresets.nameRequired')
    : taken(trimmed)
      ? t('shaders.userPresets.nameTaken')
      : undefined
  const submit = () => {
    setTouched(true)
    if (!error && !busy) onSubmit(trimmed, description.trim())
  }
  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onClose()} surfaceMotion={DIALOG_FADE_ONLY}>
      <DialogSurface className={s.surface}>
        <form
          // a validação é a do Field (mensagem do Fluent), não o balão do
          // navegador que o `required` do Input dispararia
          noValidate
          onSubmit={(e) => {
            e.preventDefault()
            submit()
          }}
        >
          <DialogBody>
            <DialogTitle>{title}</DialogTitle>
            <DialogContent className={s.content}>
              {info && <Body1 className={s.muted}>{info}</Body1>}
              <Field
                label={t('shaders.userPresets.name')}
                required
                validationMessage={touched ? error : undefined}
              >
                <Input
                  value={name}
                  maxLength={60}
                  onChange={(_, d) => {
                    setName(d.value)
                    setTouched(true)
                  }}
                />
              </Field>
              {withDescription && (
                <Field
                  label={t('shaders.userPresets.description')}
                  hint={t('shaders.userPresets.descriptionHint')}
                >
                  <Textarea
                    value={description}
                    maxLength={300}
                    resize="vertical"
                    onChange={(_, d) => setDescription(d.value)}
                  />
                </Field>
              )}
            </DialogContent>
            <DialogActions>
              <Button type="button" className={btn.secondary} onClick={onClose}>
                {t('shaders.userPresets.cancel')}
              </Button>
              <Button type="submit" appearance="primary" disabled={busy}>
                {t('shaders.userPresets.save')}
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  )
}

/** Confirmação de exclusão (alerta do Fluent: só os botões fecham). */
function DeletePresetDialog({
  preset,
  busy,
  onConfirm,
  onClose,
}: {
  preset: UserShaderPreset
  busy: boolean
  onConfirm: () => void
  onClose: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  return (
    <Dialog
      open
      modalType="alert"
      // o alerta não fecha clicando fora; Esc e o (B) do controle cancelam
      onOpenChange={(_, d) => !d.open && onClose()}
      surfaceMotion={DIALOG_FADE_ONLY}
    >
      <DialogSurface className={s.surface}>
        <DialogBody>
          <DialogTitle>{t('shaders.userPresets.deleteTitle', { name: preset.name })}</DialogTitle>
          <DialogContent>
            <Body1>
              {preset.uses > 0
                ? t('shaders.userPresets.deleteUsed', { count: preset.uses })
                : t('shaders.userPresets.deleteUnused')}
            </Body1>
          </DialogContent>
          <DialogActions>
            <Button className={btn.secondary} onClick={onClose}>
              {t('shaders.userPresets.cancel')}
            </Button>
            <Button appearance="primary" disabled={busy} onClick={onConfirm}>
              {t('shaders.userPresets.delete')}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

const lower = (s: string) => s.toLocaleLowerCase()

/** Devolve o foco ao botão "⋯" do preset (ou ao primeiro da lista, se ele
 *  saiu) quando um diálogo fecha: quem abriu o diálogo foi o item do menu,
 *  que já não existe, e o controle perderia o lugar. */
function refocusMore(id?: string) {
  requestAnimationFrame(() => {
    const own = id && document.querySelector<HTMLElement>(`[data-preset-more="${CSS.escape(id)}"]`)
    ;(own || document.querySelector<HTMLElement>('[data-preset-more]'))?.focus()
  })
}

/** Os cards da aba "Meus presets": escolher aplica no escopo; o menu de cada
 *  um renomeia, duplica ou exclui. */
export function UserPresetList({
  info,
  selected,
  busy,
  onPick,
  settingsFor,
  className,
}: {
  info: ShaderInfo
  selected: string
  busy?: boolean
  onPick: (id: string) => void
  settingsFor?: (id: string) => (() => void) | undefined
  className?: string
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)
  const presets = useUserShaderPresets()
  const label = useShaderLabel(info)
  const [editing, setEditing] = useState<{ mode: 'rename' | 'duplicate'; preset: UserShaderPreset }>()
  const [deleting, setDeleting] = useState<UserShaderPreset>()
  const list = presets.data ?? []
  const taken = (except?: string) => (name: string) =>
    list.some((p) => p.id !== except && lower(p.name) === lower(name))

  const rename = useMutation({
    mutationFn: (v: { id: string; name: string; description: string }) =>
      renameUserShaderPreset(v.id, v.name, v.description),
    onSuccess: (p) => {
      invalidateShaders(qc)
      setEditing(undefined)
      refocusMore(p.id)
      push(sysToast(t('shaders.userPresets.renamed', { name: p.name }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'renameShaderPreset')),
  })
  const duplicate = useMutation({
    mutationFn: (v: { id: string; name: string }) => duplicateUserShaderPreset(v.id, v.name),
    onSuccess: (p, v) => {
      invalidateShaders(qc)
      setEditing(undefined)
      refocusMore(v.id)
      push(sysToast(t('shaders.userPresets.duplicated', { name: p.name }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'duplicateShaderPreset')),
  })
  const remove = useMutation({
    mutationFn: (p: UserShaderPreset) => deleteUserShaderPreset(p.id),
    onSuccess: (_, p) => {
      invalidateShaders(qc)
      setDeleting(undefined)
      refocusMore()
      push(sysToast(t('shaders.userPresets.deleted', { name: p.name }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'deleteShaderPreset')),
  })
  const exportPreset = useMutation({
    mutationFn: async (p: UserShaderPreset) => {
      const folder = await pickFolder(t('shaders.userPresets.pickExportFolder'))
      if (!folder) return null
      return exportUserShaderPreset(p.id, folder)
    },
    onSuccess: (savedPath) => {
      if (!savedPath) return
      push(sysToast(t('shaders.userPresets.exported', { path: savedPath }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'exportShaderPreset')),
  })
  const importPreset = useMutation({
    mutationFn: async () => {
      const path = await pickSlangp()
      if (!path) return null
      return importUserShaderPreset(path)
    },
    onSuccess: (imported) => {
      if (!imported) return
      invalidateShaders(qc)
      if (imported.baseAvailable) {
        push(sysToast(t('shaders.userPresets.imported', { name: imported.name }), 'Success'))
      } else {
        push(
          sysToast(
            t('shaders.userPresets.importedMissingBase', { name: imported.name }),
            'Warning',
          ),
        )
      }
    },
    onError: (e) => push(errorToast(e, 'importShaderPreset')),
  })

  const off = busy || !info.gpu
  return (
    <div className={className}>
      <div className={s.bar} style={{ marginTop: 0, marginBottom: tokens.spacingVerticalS }}>
        <Button
          appearance="secondary"
          icon={<ArrowUploadRegular />}
          disabled={importPreset.isPending}
          onClick={() => importPreset.mutate()}
        >
          {t('shaders.userPresets.importSlangp')}
        </Button>
      </div>
      {presets.isSuccess && list.length === 0 && (
        <Body1 className={s.empty}>{t('shaders.userPresets.empty')}</Body1>
      )}
      {list.map((p) => {
        const count = Object.keys(p.params).length
        const parts = [
          p.baseAvailable
            ? t('shaders.userPresets.base', { name: label(p.baseSource) || p.baseName })
            : t('shaders.userPresets.baseMissing'),
          t('shaders.userPresets.changes', { count }),
        ]
        if (p.uses > 0) parts.push(t('shaders.userPresets.uses', { count: p.uses }))
        const description = [p.description, parts.join(' · ')].filter(Boolean).join(' — ')
        return (
          <ShaderCard
            key={p.id}
            title={p.name}
            description={description}
            selected={selected === p.id}
            disabled={off || !p.baseAvailable}
            onSelect={() => onPick(p.id)}
            onSettings={settingsFor?.(p.id)}
            menu={
              <Menu positioning={TOOLTIP_POSITION}>
                <MenuTrigger disableButtonEnhancement>
                  <Tooltip
                    positioning={TOOLTIP_POSITION}
                    content={t('shaders.userPresets.more', { name: p.name })}
                    relationship="label"
                  >
                    <Button
                      appearance="subtle"
                      data-preset-more={p.id}
                      icon={<MoreHorizontalRegular />}
                      // o clique/tecla no botão não pode virar seleção do card
                      onClick={(e) => e.stopPropagation()}
                      onKeyDown={(e) => e.stopPropagation()}
                    />
                  </Tooltip>
                </MenuTrigger>
                <MenuPopover>
                  <MenuList>
                    <MenuItem
                      icon={<RenameRegular />}
                      onClick={() => setEditing({ mode: 'rename', preset: p })}
                    >
                      {t('shaders.userPresets.rename')}
                    </MenuItem>
                    <MenuItem
                      icon={<CopyRegular />}
                      onClick={() => setEditing({ mode: 'duplicate', preset: p })}
                    >
                      {t('shaders.userPresets.duplicate')}
                    </MenuItem>
                    <MenuItem
                      icon={<ArrowDownloadRegular />}
                      disabled={
                        exportPreset.isPending ||
                        !p.baseAvailable ||
                        info.available.includes(p.baseSource)
                      }
                      onClick={() => exportPreset.mutate(p)}
                    >
                      {t('shaders.userPresets.exportSlangp')}
                    </MenuItem>
                    {/* o que apaga fica por último (Fluent 2 › Menu) */}
                    <MenuDivider />
                    <MenuItem icon={<DeleteRegular />} onClick={() => setDeleting(p)}>
                      {t('shaders.userPresets.delete')}
                    </MenuItem>
                  </MenuList>
                </MenuPopover>
              </Menu>
            }
          />
        )
      })}
      {editing?.mode === 'rename' && (
        <PresetNameDialog
          title={t('shaders.userPresets.renameTitle')}
          initialName={editing.preset.name}
          initialDescription={editing.preset.description}
          withDescription
          taken={taken(editing.preset.id)}
          busy={rename.isPending}
          onSubmit={(name, description) =>
            rename.mutate({ id: editing.preset.id, name, description })
          }
          onClose={() => {
            refocusMore(editing.preset.id)
            setEditing(undefined)
          }}
        />
      )}
      {editing?.mode === 'duplicate' && (
        <PresetNameDialog
          title={t('shaders.userPresets.duplicateTitle')}
          initialName={t('shaders.userPresets.copyName', { name: editing.preset.name })}
          withDescription={false}
          taken={taken()}
          busy={duplicate.isPending}
          onSubmit={(name) => duplicate.mutate({ id: editing.preset.id, name })}
          onClose={() => {
            refocusMore(editing.preset.id)
            setEditing(undefined)
          }}
        />
      )}
      {deleting && (
        <DeletePresetDialog
          preset={deleting}
          busy={remove.isPending}
          onConfirm={() => remove.mutate(deleting)}
          onClose={() => {
            refocusMore(deleting.id)
            setDeleting(undefined)
          }}
        />
      )}
    </div>
  )
}

/** "Salvar como preset…" e, quando o escopo usa um preset, "Salvar no preset
 *  X": ficam junto dos parâmetros do shader. */
export function SavePresetActions({
  info,
  scope,
  romId,
  systemId,
  selected,
  baseLabel,
}: {
  info: ShaderInfo
  scope: ShaderScope
  romId?: string
  systemId?: string
  /** O que está atribuído exatamente no escopo. */
  selected: string
  /** Nome do shader-base mostrado no diálogo. */
  baseLabel: string
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)
  const presets = useUserShaderPresets()
  const label = useShaderLabel(info)
  const [open, setOpen] = useState(false)
  // Os valores gravados agora (os sliders gravam sozinhos): lidos ao abrir o
  // diálogo, só pra mostrar quantos ajustes vão no preset.
  const saved = useQuery({
    queryKey: ['shader-params', 'save-preset', scope, romId ?? null, systemId ?? null],
    queryFn: () => getShaderParams(scope, romId, systemId),
    enabled: open,
    gcTime: 0,
    retry: false,
  })
  const changes = (saved.data ?? []).filter((p) => p.value !== p.default).length
  const current = isUserPreset(selected)
    ? presets.data?.find((p) => p.id === selected)
    : undefined

  const save = useMutation({
    mutationFn: (v: { name: string; description: string }) =>
      saveUserShaderPreset(v.name, v.description, scope, romId, systemId),
    onSuccess: (p) => {
      invalidateShaders(qc)
      setOpen(false)
      push(sysToast(t('shaders.userPresets.saved', { name: p.name }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'saveShaderPreset')),
  })
  const update = useMutation({
    mutationFn: (id: string) => updateUserShaderPreset(id, scope, romId, systemId),
    onSuccess: (p) => {
      invalidateShaders(qc)
      push(sysToast(t('shaders.userPresets.updated', { name: p.name }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'updateShaderPreset')),
  })

  const base = current ? label(current.baseSource) || current.baseName : baseLabel
  return (
    <div className={s.bar}>
      <Button icon={<SaveRegular />} disabled={save.isPending} onClick={() => setOpen(true)}>
        {t('shaders.userPresets.saveAs')}
      </Button>
      {current && (
        <Button disabled={update.isPending} onClick={() => update.mutate(current.id)}>
          {t('shaders.userPresets.saveInto', { name: current.name })}
        </Button>
      )}
      {open && (
        <PresetNameDialog
          title={t('shaders.userPresets.saveTitle')}
          initialName=""
          withDescription
          info={
            saved.isSuccess
              ? `${t('shaders.userPresets.base', { name: base })} · ${t('shaders.userPresets.changes', { count: changes })}`
              : t('shaders.userPresets.base', { name: base })
          }
          taken={(name) => (presets.data ?? []).some((p) => lower(p.name) === lower(name))}
          busy={save.isPending}
          onSubmit={(name, description) => save.mutate({ name, description })}
          onClose={() => setOpen(false)}
        />
      )}
    </div>
  )
}
