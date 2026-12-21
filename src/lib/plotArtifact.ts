import { resolvePlotArtifact } from './api'

export type PlotDestination = 'screen' | 'slide' | 'publication' | 'pdf'

function cleanPlotName(source: string): string {
  return source.replace(/^\.?\/?plots\//, '').split(/[?#]/)[0]
}

export interface PlotDestinationSwap {
  frame: HTMLIFrameElement
  chapterPath: string
  source: string
  destination: PlotDestination
  publicationUrl: string
  urlFor: (relative: string) => string | null
}

/**
 * Swaps an HTML plot iframe to its destination artifact when one exists.
 *
 * The iframe always starts on the publication URL. If resolution rejects or
 * the swapped frame fails to load, the publication artifact stays/returns —
 * publication is the terminal fallback.
 */
export async function applyPlotDestination(swap: PlotDestinationSwap): Promise<void> {
  const { frame, chapterPath, source, destination, publicationUrl, urlFor } = swap
  const name = cleanPlotName(source)
  const originalWidth = frame.dataset.plotWidth ?? ''
  const originalHeight = frame.dataset.plotHeight ?? ''

  const restorePublication = (): void => {
    if (!frame.isConnected) return
    if (frame.getAttribute('src') !== publicationUrl) {
      frame.setAttribute('src', publicationUrl)
    }
    frame.dataset.resolvedDestination = 'publication'
    frame.dataset.artifactFallback = '1'
    if (originalWidth) frame.dataset.plotWidth = originalWidth
    else delete frame.dataset.plotWidth
    if (originalHeight) frame.dataset.plotHeight = originalHeight
    else delete frame.dataset.plotHeight
  }

  frame.addEventListener('error', restorePublication)
  try {
    const artifact = await resolvePlotArtifact(chapterPath, name, destination)
    if (!frame.isConnected) return
    frame.dataset.resolvedDestination = artifact.resolvedDestination
    frame.dataset.artifactFallback = artifact.fallback ? '1' : '0'
    if (artifact.width) frame.dataset.plotWidth = String(artifact.width)
    if (artifact.height) frame.dataset.plotHeight = String(artifact.height)
    if (artifact.name !== name) {
      const target = urlFor(`plots/${artifact.name}`)
      if (target && target !== publicationUrl) frame.setAttribute('src', target)
    }
  } catch {
    restorePublication()
  }
}
