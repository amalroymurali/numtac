/**
 * Column-resize drag shared by the chapter list and the editor/preview split.
 *
 * A full-window shield is placed above the app while dragging: without it the
 * pointer would enter the preview `<iframe>` and the parent window would stop
 * receiving `pointermove` mid-drag.
 */
export function startColumnDrag(
  event: PointerEvent,
  onMove: (clientX: number) => void,
): void {
  event.preventDefault()

  const root = document.documentElement
  const previousCursor = root.style.cursor
  root.style.cursor = 'col-resize'
  document.body.style.userSelect = 'none'

  const shield = document.createElement('div')
  shield.style.cssText =
    'position:fixed;inset:0;z-index:9999;cursor:col-resize;background:transparent;'
  document.body.append(shield)

  const move = (moveEvent: PointerEvent) => onMove(moveEvent.clientX)
  const end = () => {
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', end)
    window.removeEventListener('pointercancel', end)
    shield.remove()
    root.style.cursor = previousCursor
    document.body.style.userSelect = ''
  }

  window.addEventListener('pointermove', move)
  window.addEventListener('pointerup', end)
  window.addEventListener('pointercancel', end)
}
