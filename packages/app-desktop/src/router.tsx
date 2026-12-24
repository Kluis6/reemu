import type { ComponentType } from 'react'
import { createHashRouter, Navigate, useParams } from 'react-router-dom'
import { AppShell } from './layouts/AppShell'
import { RootLayout } from './layouts/RootLayout'
import { Home } from './screens/Home'
import { Library } from './screens/Library'
import { RouteError } from './components/RouteError'
import { PlatformLibrary } from './screens/PlatformLibrary'

/**
 * Rota carregada sob demanda (`lazy` do React Router 7): o código da tela só
 * baixa na primeira visita, e o pacote inicial fica com a casca, a Início e a
 * Biblioteca. Enquanto o módulo chega, a tela anterior continua na tela.
 * `pick` escolhe o componente exportado; `props` fixa as do caminho.
 */
function page<M, P extends object>(
  load: () => Promise<M>,
  pick: (m: M) => ComponentType<P>,
  props?: P,
) {
  return async () => {
    const C = pick(await load())
    return { Component: props ? () => <C {...props} /> : (C as ComponentType) }
  }
}


/**
 * Hash router (a webview do Tauri não tem servidor, então nada de history
 * mode). Modelo "launcher": Biblioteca/Configurações são telas cheias e
 * opacas (`AppShell`); só `/play/:romId` fica transparente pro vídeo nativo
 * aparecer atrás.
 */
export const router = createHashRouter([
  {
    element: <RootLayout />,
    errorElement: <RouteError />,
    children: [
      {
        element: <AppShell />,
        children: [
          {
            // Erro numa tela aparece DENTRO da casca (rail/topbar seguem de
            // pé) — ver components/RouteError.
            errorElement: <RouteError />,
            children: [
              { index: true, element: <Home /> },
              { path: 'library', element: <Library /> },
              { path: 'library/:platform', element: <PlatformLibrary /> },
              { path: 'rom/:romId', lazy: page(() => import('./screens/RomDetail'), (m) => m.RomDetail) },
              { path: 'pc-game/:gameKey', lazy: page(() => import('./screens/PcGameDetail'), (m) => m.PcGameDetail) },
              { path: 'conquistas', lazy: page(() => import('./screens/Achievements'), (m) => m.Achievements) },
              { path: 'rankings', lazy: page(() => import('./screens/Rankings'), (m) => m.Rankings) },
              { path: 'rede', lazy: page(() => import('./screens/Network'), (m) => m.Network) },
              { path: 'rede/:contactId', lazy: page(() => import('./screens/ContactProfile'), (m) => m.ContactProfile) },
              { path: 'radar', lazy: page(() => import('./screens/CreatorRadar'), (m) => m.CreatorRadar) },
              { path: 'artigos', lazy: page(() => import('./screens/Articles'), (m) => m.Articles) },
              { path: 'artigos/:articleId', lazy: page(() => import('./screens/ArticleReader'), (m) => m.ArticleReader) },
              { path: 'mensagens', lazy: page(() => import('./screens/Messages'), (m) => m.Messages) },
              { path: 'perfil', lazy: page(() => import('./screens/ProfilePage'), (m) => m.ProfilePage) },
              { path: 'live-seat/:liveId', lazy: page(() => import('./screens/LiveSeatGuestScreen'), (m) => m.LiveSeatGuestScreen) },
              {
                path: 'settings',
                lazy: page(() => import('./layouts/SettingsLayout'), (m) => m.SettingsLayout),
                children: [
                  { index: true, lazy: page(() => import('./screens/settings/SettingsHome'), (m) => m.SettingsHome) },
                  { path: 'conta', lazy: page(() => import('./screens/settings/SettingsHome'), (m) => m.SettingsGroupHub, { groupKey: 'conta' as const }) },
                  { path: 'dispositivos', lazy: page(() => import('./screens/settings/SettingsHome'), (m) => m.SettingsGroupHub, { groupKey: 'dispositivos' as const }) },
                  { path: 'jogos', lazy: page(() => import('./screens/settings/SettingsHome'), (m) => m.SettingsGroupHub, { groupKey: 'jogos' as const }) },
                  { path: 'perfil', lazy: page(() => import('./screens/settings/SettingsProfile'), (m) => m.SettingsProfile) },
                  { path: 'sincronizacao', lazy: page(() => import('./screens/settings/SettingsSync'), (m) => m.SettingsSync) },
                  { path: 'jogos-pc', lazy: page(() => import('./screens/settings/SettingsPcGames'), (m) => m.SettingsPcGames) },
                  { path: 'conquistas', lazy: page(() => import('./screens/settings/SettingsAchievements'), (m) => m.SettingsAchievements) },
                  { path: 'aparencia', lazy: page(() => import('./screens/settings/SettingsAppearance'), (m) => m.SettingsAppearance) },
                  { path: 'aparencia/temas', lazy: page(() => import('./screens/settings/SettingsAppearance'), (m) => m.SettingsAppearance, { section: 'temas' as const }) },
                  { path: 'aparencia/papel-de-parede', lazy: page(() => import('./screens/settings/SettingsAppearance'), (m) => m.SettingsAppearance, { section: 'papel-de-parede' as const }) },
                  { path: 'aparencia/protecao-de-tela', lazy: page(() => import('./screens/settings/SettingsScreensaver'), (m) => m.SettingsScreensaver) },
                  // Decorações saiu de Aparência para Emuladores (2026-12-20): os
                  // endereços antigos (avisos guardados, atalhos) redirecionam.
                  { path: 'aparencia/decoracoes', element: <Navigate to="/settings/decoracoes" replace /> },
                  { path: 'aparencia/decoracoes/proporcao', element: <Navigate to="/settings/sistema/opcoes" replace /> },
                  { path: 'aparencia/decoracoes/shaders', element: <Navigate to="/settings/decoracoes/shaders" replace /> },
                  { path: 'aparencia/decoracoes/molduras', element: <Navigate to="/settings/decoracoes/molduras" replace /> },
                  { path: 'acessibilidade', lazy: page(() => import('./screens/settings/SettingsAccessibility'), (m) => m.SettingsAccessibility) },
                  { path: 'biblioteca', lazy: page(() => import('./screens/settings/SettingsLibrary'), (m) => m.SettingsLibrary) },
                  { path: 'audio', lazy: page(() => import('./screens/settings/SettingsAudio'), (m) => m.SettingsAudio) },
                  { path: 'video', element: <Navigate to="/settings/decoracoes" replace /> },
                  { path: 'video/proporcao', element: <Navigate to="/settings/sistema/opcoes" replace /> },
                  { path: 'video/shaders', element: <Navigate to="/settings/decoracoes/shaders" replace /> },
                  { path: 'video/molduras', element: <Navigate to="/settings/decoracoes/molduras" replace /> },
                  { path: 'metadata', lazy: page(() => import('./screens/settings/SettingsMetadata'), (m) => m.SettingsMetadata) },
                  { path: 'hotkeys', lazy: page(() => import('./screens/settings/SettingsHotkeys'), (m) => m.SettingsHotkeys) },
                  { path: 'controllers', lazy: page(() => import('./screens/settings/SettingsControllers'), (m) => m.SettingsControllers) },
                  { path: 'tv', lazy: page(() => import('./screens/settings/SettingsRemotePlay'), (m) => m.SettingsRemotePlay) },
                  { path: 'jogo-online', lazy: page(() => import('./screens/settings/SettingsNetplay'), (m) => m.SettingsNetplay) },
                  { path: 'emuladores', lazy: page(() => import('./screens/settings/SettingsEmulators'), (m) => m.SettingsEmulators) },
                  { path: 'emuladores/nucleos', lazy: page(() => import('./screens/settings/SettingsCores'), (m) => m.SettingsCores) },
                  { path: 'emuladores/nucleos/:coreId', lazy: page(() => import('./screens/settings/SettingsCoreDetail'), (m) => m.SettingsCoreDetail) },
                  { path: 'emuladores/bios', lazy: page(() => import('./screens/settings/SettingsBios'), (m) => m.SettingsBios) },
                  { path: 'emuladores/decoracoes', element: <Navigate to="/settings/decoracoes" replace /> },
                  { path: 'emuladores/decoracoes/shaders', element: <Navigate to="/settings/decoracoes/shaders" replace /> },
                  { path: 'emuladores/decoracoes/molduras', element: <Navigate to="/settings/decoracoes/molduras" replace /> },
                  { path: 'decoracoes', lazy: page(() => import('./screens/settings/SettingsVideo'), (m) => m.SettingsVideo) },
                  { path: 'decoracoes/shaders', lazy: page(() => import('./screens/settings/SettingsVideo'), (m) => m.SettingsVideo, { section: 'shaders' as const }) },
                  { path: 'decoracoes/molduras', lazy: page(() => import('./screens/settings/SettingsVideo'), (m) => m.SettingsVideo, { section: 'molduras' as const }) },
                  // endereços de antes da categoria Emuladores (avisos guardados, atalhos)
                  { path: 'cores', element: <Navigate to="/settings/emuladores/nucleos" replace /> },
                  { path: 'cores/:coreId', element: <OldCoreRoute /> },
                  { path: 'bios', element: <Navigate to="/settings/emuladores/bios" replace /> },
                  { path: 'sistema', lazy: page(() => import('./screens/settings/SettingsSystem'), (m) => m.SettingsSystem) },
                  { path: 'sistema/opcoes', lazy: page(() => import('./screens/settings/SettingsSystem'), (m) => m.SettingsSystem, { section: 'opcoes' as const }) },
                  { path: 'sistema/hardware', lazy: page(() => import('./screens/settings/SettingsSystem'), (m) => m.SettingsSystem, { section: 'hardware' as const }) },
                  { path: 'sistema/sobre', lazy: page(() => import('./screens/settings/SettingsSystem'), (m) => m.SettingsSystem, { section: 'sobre' as const }) },
                ],
              },
            ],
          },
        ],
      },
      { path: 'onboarding', lazy: page(() => import('./screens/Onboarding'), (m) => m.Onboarding) },
      { path: 'play/:romId', lazy: page(() => import('./screens/PlayScreen'), (m) => m.PlayScreen) },
      { path: '*', element: <Navigate to="/" replace /> },
    ],
  },
])

/** `/settings/cores/:coreId` de antes da categoria Emuladores. */
function OldCoreRoute() {
  const { coreId = '' } = useParams()
  return <Navigate to={`/settings/emuladores/nucleos/${encodeURIComponent(coreId)}`} replace />
}
