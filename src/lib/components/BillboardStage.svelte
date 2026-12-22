<script lang="ts">
  import { onDestroy } from 'svelte'
  import type { BillboardCard as Card, CardRow, ChapterEntry } from '../api'
  import { billboard } from '../billboard.svelte'
  import BillboardCard from './BillboardCard.svelte'
  import CardComposer from './CardComposer.svelte'
  import ScanBanner from './ScanBanner.svelte'

  let { chapter }: { chapter: ChapterEntry } = $props()

  type ComposerMode = 'add' | 'edit' | 'revise' | 'revise-missing'
  type ComposerState = {
    mode: ComposerMode
    title: string
    rows: CardRow[]
    source: string | null
    section: string
    titleEditable: boolean
  }

  let composer = $state<ComposerState | null>(null)
  let composerBusy = $state(false)
  let pendingDelete = $state<string | null>(null)
  let deleteTimer: ReturnType<typeof setTimeout> | undefined

  $effect(() => {
    const path = chapter.path
    composer = null
    pendingDelete = null
    void billboard.load(path, true)
  })

  onDestroy(() => {
    if (deleteTimer) clearTimeout(deleteTimer)
  })

  let view = $derived(billboard.view)
  let realSections = $derived(
    (view?.sections ?? []).filter((section) => !section.synthetic),
  )
  let missingSection = $derived(
    (view?.sections ?? []).find((section) => section.synthetic) ?? null,
  )
  let sectionNames = $derived(realSections.map((section) => section.title))
  let allCards = $derived((view?.sections ?? []).flatMap((section) => section.cards))
  let activeCount = $derived(
    allCards.filter((card) =>
      ['signed', 'revising', 'stale', 'retiring', 'missing'].includes(card.state),
    ).length,
  )
  let draftCount = $derived(
    allCards.filter((card) =>
      ['draft', 'awaitingSignature', 'retired', 'malformed'].includes(card.state),
    ).length,
  )
  let missingCount = $derived(missingSection?.cards.length ?? 0)

  function normalizeTitle(value: string): string {
    return value.trim().replace(/\s+/g, ' ').toLowerCase()
  }

  function isDuplicate(card: Card): boolean {
    if (card.state === 'missing') return false
    const key = normalizeTitle(card.title)
    let count = 0
    for (const section of realSections) {
      for (const item of section.cards) {
        if (normalizeTitle(item.title) === key) count += 1
      }
    }
    return count > 1
  }

  function defaultSection(): string {
    const nonEmpty = realSections.find((section) => section.cards.length > 0)
    return nonEmpty?.title ?? realSections[0]?.title ?? 'General'
  }

  function openAdd(section?: string): void {
    billboard.clearMessage()
    composer = {
      mode: 'add',
      title: '',
      rows: [{ variable: '', value: '' }],
      source: null,
      section: section ?? defaultSection(),
      titleEditable: true,
    }
  }

  function openEdit(card: Card): void {
    billboard.clearMessage()
    composer = {
      mode: 'edit',
      title: card.title,
      rows: card.rows.map((row) => ({ ...row })),
      source: card.source,
      section: card.section,
      titleEditable: true,
    }
  }

  function openRevise(card: Card): void {
    billboard.clearMessage()
    if (card.state === 'missing' && card.mandate) {
      composer = {
        mode: 'revise-missing',
        title: card.title,
        rows: card.mandate.rows.map((row) => ({ ...row })),
        source: null,
        section: 'Recovered',
        titleEditable: false,
      }
      return
    }
    composer = {
      mode: 'revise',
      title: card.title,
      rows: card.rows.map((row) => ({ ...row })),
      source: card.source,
      section: card.section,
      titleEditable: false,
    }
  }

  async function submitComposer(payload: {
    section: string
    title: string
    rows: CardRow[]
    source: string | null
  }): Promise<void> {
    const current = composer
    if (!current || composerBusy) return
    const path = chapter.path
    composerBusy = true
    billboard.clearMessage()
    try {
      if (current.mode === 'add') {
        const ok = await billboard.addCard(
          path,
          payload.section,
          payload.title,
          payload.rows,
          payload.source,
        )
        if (ok) composer = null
      } else if (current.mode === 'edit') {
        const ok = await billboard.updateCard(
          path,
          current.title,
          payload.rows,
          false,
          payload.title,
        )
        if (ok) composer = null
      } else if (current.mode === 'revise') {
        const ok = await billboard.updateCard(path, current.title, payload.rows, true)
        if (!ok) return
        composer = null
        await billboard.proposeSign(path, current.title)
      } else {
        const ok = await billboard.addCard(
          path,
          'Recovered',
          current.title,
          payload.rows,
          payload.source,
        )
        if (!ok) return
        composer = null
        await billboard.proposeSign(path, current.title)
      }
    } finally {
      composerBusy = false
    }
  }

  async function handleSign(card: Card): Promise<void> {
    billboard.clearMessage()
    await billboard.proposeSign(chapter.path, card.title)
  }

  async function handleRetire(card: Card): Promise<void> {
    billboard.clearMessage()
    await billboard.proposeRetire(chapter.path, card.title)
  }

  async function handleRestore(card: Card): Promise<void> {
    billboard.clearMessage()
    await billboard.restoreCard(chapter.path, card.title)
  }

  function handleRemove(card: Card): void {
    if (pendingDelete === card.title) {
      pendingDelete = null
      if (deleteTimer) clearTimeout(deleteTimer)
      billboard.clearMessage()
      void billboard.removeCard(chapter.path, card.title)
      return
    }
    pendingDelete = card.title
    if (deleteTimer) clearTimeout(deleteTimer)
    deleteTimer = setTimeout(() => {
      if (pendingDelete === card.title) pendingDelete = null
    }, 3200)
  }

  async function handleMoveCard(
    card: Card,
    section: string,
    index: number,
  ): Promise<void> {
    billboard.error = null
    await billboard.moveCard(chapter.path, card.title, section, index)
  }

  async function handleMoveSection(title: string, index: number): Promise<void> {
    if (index < 0 || index >= realSections.length) return
    billboard.error = null
    await billboard.moveSection(chapter.path, title, index)
  }

  let composerHeading = $derived(
    composer?.mode === 'edit'
      ? 'Edit card'
      : composer?.mode === 'revise'
        ? 'Revise & sign card'
        : composer?.mode === 'revise-missing'
          ? 'Revise missing mandate'
          : 'New BillBoard card',
  )
  let composerLabel = $derived(
    composer?.mode === 'add'
      ? 'Add to BillBoard'
      : composer?.mode === 'edit'
        ? 'Save changes'
        : 'Save revision & propose',
  )
</script>

<div class="billboard-stage">
  <header class="board-head">
    <div class="head-title">
      <h2>BillBoard</h2>
      <p>
        Cards of variable/value rows. Only a <strong>signed Decision</strong>
        makes a card a mandate; drafts are informational.
      </p>
    </div>
    <div class="stats" aria-label="BillBoard summary">
      <span class="stat active"><strong>{activeCount}</strong> in force</span>
      <span class="stat"><strong>{draftCount}</strong> unsigned</span>
      {#if missingCount > 0}
        <span class="stat missing"><strong>{missingCount}</strong> off board</span>
      {/if}
    </div>
    <div class="head-actions">
      <button
        type="button"
        class="ghost refresh-board"
        title="Reload BillBoard from disk and the Decision log"
        disabled={billboard.loading}
        onclick={() => void billboard.load(chapter.path, true)}
      >↻ Refresh</button>
      <button type="button" class="primary add-card-btn" onclick={() => openAdd()}>
        ＋ Add card
      </button>
    </div>
  </header>

  <ScanBanner />

  {#if billboard.error && !composer}
    <div class="banner error" role="alert">
      <span>{billboard.error}</span>
      <span class="spacer"></span>
      <button type="button" onclick={() => billboard.clearMessage()}>Dismiss</button>
    </div>
  {:else if billboard.notice && !composer}
    <div class="banner ok" role="status">
      <span>{billboard.notice}</span>
      <span class="spacer"></span>
      <button type="button" onclick={() => billboard.clearMessage()}>Dismiss</button>
    </div>
  {/if}

  {#if view && view.parseErrors.length > 0}
    <div class="banner warn parse-errors" role="status">
      {#each view.parseErrors as message (message)}
        <div>{message}</div>
      {/each}
    </div>
  {/if}

  <div class="canvas" class:empty-canvas={!view || realSections.length === 0}>
    {#if billboard.loading && !view}
      <p class="state">Reading BillBoard…</p>
    {:else if !view}
      <div class="state error-state">
        <p>{billboard.error ?? 'The BillBoard could not be read.'}</p>
        <button type="button" class="ghost" onclick={() => void billboard.load(chapter.path, true)}>
          Try again
        </button>
      </div>
    {:else}
      {#if missingSection && missingSection.cards.length > 0}
        <section class="section-band synthetic" data-section="signed-mandates-not-on-board">
          <header class="section-head synthetic-head">
            <span class="rule" aria-hidden="true"></span>
            <h3>{missingSection.title}</h3>
            <span class="section-count">{missingSection.cards.length}</span>
            <span class="section-hint">Signed Decisions still in force with no card on the board</span>
          </header>
          <div class="grid">
            {#each missingSection.cards as card (card.title)}
              <BillboardCard
                {card}
                sectionTitle={missingSection.title}
                index={0}
                count={missingSection.cards.length}
                sections={realSections}
                signing={billboard.checking === card.title}
                scanbusy={billboard.checking !== null}
                onedit={openEdit}
                onrevise={openRevise}
                onretire={handleRetire}
                onsign={handleSign}
                onrestore={handleRestore}
                onremove={handleRemove}
                onmovecard={handleMoveCard}
                onopendecision={(id) => billboard.focusDecision(id)}
              />
            {/each}
          </div>
        </section>
      {/if}

      {#each realSections as section, sectionIndex (section.title)}
        <section class="section-band" data-section={section.title}>
          <header class="section-head">
            <span class="rule" aria-hidden="true"></span>
            <h3>{section.title}</h3>
            <span class="section-count">{section.cards.length}</span>
            <span class="spacer"></span>
            <button
              type="button"
              class="ghost section-add"
              title="Add a card to {section.title}"
              onclick={() => openAdd(section.title)}
            >＋ Card</button>
            <button
              type="button"
              class="move-section"
              title="Move section earlier"
              aria-label="Move section {section.title} earlier"
              disabled={sectionIndex === 0}
              onclick={() => void handleMoveSection(section.title, sectionIndex - 1)}
            >↑</button>
            <button
              type="button"
              class="move-section"
              title="Move section later"
              aria-label="Move section {section.title} later"
              disabled={sectionIndex >= realSections.length - 1}
              onclick={() => void handleMoveSection(section.title, sectionIndex + 1)}
            >↓</button>
          </header>

          {#if section.cards.length === 0}
            <p class="section-empty">No cards in this section yet.</p>
          {:else}
            <div class="grid">
              {#each section.cards as card, index (card.title + index)}
                <BillboardCard
                  {card}
                  sectionTitle={section.title}
                  {index}
                  count={section.cards.length}
                  sections={realSections}
                  duplicate={isDuplicate(card)}
                  confirmRemove={pendingDelete === card.title}
                  signing={billboard.checking === card.title}
                  scanbusy={billboard.checking !== null}
                  onedit={openEdit}
                  onrevise={openRevise}
                  onretire={handleRetire}
                  onsign={handleSign}
                  onrestore={handleRestore}
                  onremove={handleRemove}
                  onmovecard={handleMoveCard}
                  onopendecision={(id) => billboard.focusDecision(id)}
                />
              {/each}
            </div>
          {/if}
        </section>
      {/each}

      {#if realSections.length === 0}
        <div class="empty-state">
          <h3>The board is empty</h3>
          <p>
            Add a card here, or select prose in <strong>Instructions</strong> or
            <strong>ScratchPad</strong> and press <strong>Card from selection</strong>.
            Cards stay unsigned until you propose and sign a Decision.
          </p>
          <button type="button" class="primary" onclick={() => openAdd()}>
            ＋ Add the first card
          </button>
        </div>
      {/if}
    {/if}
  </div>
</div>

<CardComposer
  open={composer !== null}
  heading={composerHeading}
  initialTitle={composer?.title ?? ''}
  initialRows={composer?.rows ?? []}
  initialSource={composer?.source ?? null}
  initialSection={composer?.section ?? 'General'}
  sections={sectionNames}
  showSection={composer?.mode === 'add'}
  titleEditable={composer?.titleEditable ?? true}
  busy={composerBusy}
  error={billboard.error}
  submitLabel={composerLabel}
  onclose={() => {
    if (composerBusy) return
    composer = null
    billboard.clearMessage()
  }}
  onconfirm={(payload) => void submitComposer(payload)}
/>

<style>
  .billboard-stage {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg);
  }

  .board-head {
    flex: none;
    display: flex;
    align-items: center;
    gap: 0.85rem;
    flex-wrap: wrap;
    padding: 0.7rem 1.05rem;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }

  .head-title {
    min-width: 12rem;
    flex: 1 1 22rem;
  }

  .head-title h2 {
    margin: 0;
    font-size: 1rem;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .head-title p {
    margin: 0.2rem 0 0;
    font-size: 0.75rem;
    line-height: 1.45;
    color: var(--muted);
  }

  .head-title strong {
    color: var(--text);
    font-weight: 600;
  }

  .stats {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.72rem;
    color: var(--muted);
  }

  .stat {
    display: inline-flex;
    align-items: baseline;
    gap: 0.22rem;
    padding: 0.2rem 0.5rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--bg);
  }

  .stat strong {
    font-size: 0.8rem;
    font-weight: 700;
    color: var(--text);
    font-variant-numeric: tabular-nums;
  }

  .stat.active {
    border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  }

  .stat.active strong {
    color: var(--accent);
  }

  .stat.missing {
    border-color: color-mix(in srgb, var(--warn) 50%, var(--border));
    color: var(--warn);
  }

  .head-actions {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  button.ghost {
    appearance: none;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 0.75rem;
    padding: 0.3rem 0.58rem;
    cursor: pointer;
  }

  button.ghost:hover:not(:disabled) {
    background: var(--hover);
  }

  button.primary {
    appearance: none;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: var(--accent);
    color: #fff;
    font: inherit;
    font-size: 0.76rem;
    font-weight: 600;
    padding: 0.34rem 0.72rem;
    cursor: pointer;
  }

  button.primary:hover:not(:disabled) {
    filter: brightness(1.06);
  }

  button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .banner {
    flex: none;
    display: flex;
    align-items: center;
    gap: 0.55rem;
    flex-wrap: wrap;
    padding: 0.45rem 0.85rem;
    font-size: 0.76rem;
    border-bottom: 1px solid var(--border);
  }

  .banner.ok {
    background: color-mix(in srgb, var(--ok) 10%, transparent);
    color: var(--ok);
  }

  .banner.warn {
    background: color-mix(in srgb, var(--warn) 12%, transparent);
    color: var(--warn);
  }

  .banner.error {
    background: color-mix(in srgb, var(--danger) 11%, transparent);
    color: var(--danger);
  }

  .banner button {
    appearance: none;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 0.7rem;
    font-weight: 600;
    text-decoration: underline;
    cursor: pointer;
    padding: 0;
  }

  .parse-errors {
    flex-direction: column;
    align-items: flex-start;
    gap: 0.2rem;
    font-family: var(--mono);
    font-size: 0.68rem;
  }

  .canvas {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 1.15rem 1.35rem 2.6rem;
    background-color: var(--bg);
    background-image:
      linear-gradient(to right, color-mix(in srgb, var(--border) 55%, transparent) 1px, transparent 1px),
      linear-gradient(to bottom, color-mix(in srgb, var(--border) 55%, transparent) 1px, transparent 1px);
    background-size: 28px 28px;
  }

  .canvas.empty-canvas {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
  }

  .state {
    color: var(--muted);
    font-size: 0.82rem;
    text-align: center;
    padding: 2rem;
  }

  .error-state p {
    color: var(--danger);
  }

  .section-band {
    margin-bottom: 1.5rem;
  }

  .section-head {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 0.65rem;
    padding-bottom: 0.38rem;
    border-bottom: 2px solid var(--border-strong);
  }

  .section-head .rule {
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 2px;
    background: var(--accent);
    flex: none;
  }

  .section-head h3 {
    margin: 0;
    font-size: 0.78rem;
    font-weight: 750;
    letter-spacing: 0.085em;
    text-transform: uppercase;
  }

  .section-count {
    font-family: var(--mono);
    font-size: 0.66rem;
    color: var(--muted);
    padding: 0.05rem 0.32rem;
    border: 1px solid var(--border);
    border-radius: 999px;
  }

  .section-hint {
    margin-left: 0.25rem;
    font-size: 0.68rem;
    color: var(--muted);
    font-style: italic;
  }

  .synthetic-head {
    border-bottom-style: dashed;
    border-bottom-color: color-mix(in srgb, var(--accent) 55%, var(--border));
  }

  .synthetic-head .rule {
    background: var(--warn);
  }

  .spacer {
    flex: 1 1 auto;
  }

  .section-add {
    font-size: 0.7rem !important;
    padding: 0.2rem 0.45rem !important;
  }

  .move-section {
    appearance: none;
    width: 1.45rem;
    height: 1.45rem;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: 0.7rem;
    line-height: 1;
    cursor: pointer;
  }

  .move-section:hover:not(:disabled) {
    background: var(--hover);
    color: var(--text);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(18.5rem, 1fr));
    gap: 0.75rem;
    align-items: start;
  }

  .section-empty {
    margin: 0.25rem 0;
    padding: 0.8rem;
    border: 1px dashed var(--border);
    border-radius: 8px;
    color: var(--muted);
    font-size: 0.75rem;
    text-align: center;
  }

  .empty-state {
    max-width: 32rem;
    margin: 2rem auto;
    padding: 1.5rem;
    text-align: center;
    border: 1px dashed var(--border-strong);
    border-radius: 10px;
    background: var(--panel);
  }

  .empty-state h3 {
    margin: 0 0 0.45rem;
    font-size: 0.95rem;
  }

  .empty-state p {
    margin: 0 0 1rem;
    font-size: 0.8rem;
    line-height: 1.55;
    color: var(--muted);
  }
</style>
