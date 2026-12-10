// @vitest-environment happy-dom
import { act, useRef } from 'react'
import { createRoot } from 'react-dom/client'
import { createMemoryRouter, Outlet, RouterProvider, useLocation } from 'react-router-dom'
import { expect, it, vi } from 'vitest'
import { useNavHints } from './useNavHints'

vi.mock('react-i18next', () => {
  const t = (key: string) => key
  return { useTranslation: () => ({ t }) }
})

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

function Shell() {
  const scroll = useRef<HTMLDivElement>(null)
  const { pathname } = useLocation()
  const hints = useNavHints(scroll, !pathname.startsWith('/settings'))
  return (
    <>
      <div ref={scroll}><Outlet /></div>
      <output>{hints.map(({ glyph }) => glyph).join(' ')}</output>
    </>
  )
}

it('atualiza Y e LB/RB quando muda para uma página sem busca nem abas', async () => {
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  const bounds = vi.spyOn(Element.prototype, 'getBoundingClientRect')
    .mockReturnValue(new DOMRect(0, 0, 10, 10))
  const router = createMemoryRouter([{
    element: <Shell />,
    children: [
      {
        path: '/library',
        element: <div role="tablist"><button role="tab">Jogos</button><button role="tab">Favoritos</button></div>,
      },
      { path: '/settings', element: <h1>Configurações</h1> },
    ],
  }], { initialEntries: ['/library'] })

  try {
    await act(async () => root.render(<RouterProvider router={router} />))
    expect(host.querySelector('output')?.textContent).toBe('A B Y LB/RB')

    await act(async () => router.navigate('/settings'))
    expect(host.querySelector('output')?.textContent).toBe('A B')
  } finally {
    await act(async () => root.unmount())
    bounds.mockRestore()
    host.remove()
  }
})
