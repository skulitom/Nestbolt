import { useEffect, useState } from 'preact/hooks';
import { download } from './download';
import { quoteLayout } from './engine';
import { fileStem } from './export-names';
import { LengthInput, LIMITS } from './length-input';
import { NumberInput } from './number-input';
import { loadShopPricing, saveShopPricing } from './storage';
import type { Pricing, QuoteResult } from './types';
import { cutLengthText } from './units';
import type { AppState } from './use-app';

/** The prices and what the layout on screen costs with them. */
export function useQuote(app: AppState) {
  const { job: { library, request }, result } = app;
  const [pricing, setPricing] = useState<Pricing>(() => loadShopPricing());
  const [quote, setQuote] = useState<QuoteResult | null>(null);
  useEffect(() => {
    if (!result?.validation.valid || !library) { setQuote(null); return; }
    let cancelled = false;
    quoteLayout(library, request, result.layout, pricing)
      .then((q) => { if (!cancelled) setQuote(q); })
      .catch(() => { if (!cancelled) setQuote(null); });
    return () => { cancelled = true; };
  }, [library, request, result, pricing]);

  const updatePricing = (patch: Partial<Pricing>) => {
    setPricing((current) => {
      const next = { ...current, ...patch };
      saveShopPricing(next);
      return next;
    });
  };
  return { pricing, quote, updatePricing };
}

/** A price box's number: empty, negative or not a number stores nothing. */
const optNum = (text: string): number | undefined => {
  const raw = text.trim();
  if (!raw) return undefined;
  const v = Number(raw);
  return Number.isFinite(v) && v >= 0 ? v : undefined;
};

/** The length of the cuts, and a quote. */
export function QuotePanel({ app, quoting }: { app: AppState; quoting: ReturnType<typeof useQuote> }) {
  const { job: { name }, unit } = app;
  const { pricing, quote, updatePricing } = quoting;
  if (!quote) return null;
  return (
    <details class="quote-report">
      <summary>
        Cut summary &amp; quote — {cutLengthText(quote.quote.net_cut_length_mm, unit)} cut · {quote.quote.total_pierces} pierces
        {quote.quote.estimated_cut_seconds ? ` · ${(quote.quote.estimated_cut_seconds / 60).toFixed(1)} min` : ''}
        {quote.quote.costs ? ` · ${quote.quote.costs.currency} ${quote.quote.costs.total_cost.toFixed(2)}` : ''}
      </summary>
      <div class="grid quote-inputs">
        <label>Sheet cost <NumberInput min={0} step={0.5} placeholder="0" aria-label="Sheet cost"
          value={pricing.sheet_cost} toValue={optNum} onValue={(v) => updatePricing({ sheet_cost: v })} /></label>
        <label>Cut speed ({unit}/min) <LengthInput limits={LIMITS.speed} unit={unit} placeholder={unit === 'mm' ? '1200' : '47'} aria-label={`Cut speed ${unit} per min`}
          mm={pricing.cut_speed_mm_per_min} onMm={(v, text) => updatePricing({ cut_speed_mm_per_min: text.trim() && Number.isFinite(v) && v > 0 ? v : undefined })} /></label>
        <label>Pierce (s) <NumberInput min={0} step={0.1} placeholder="0" aria-label="Pierce seconds"
          value={pricing.pierce_seconds} toValue={(t) => optNum(t) ?? 0} onValue={(v) => updatePricing({ pierce_seconds: v })} /></label>
        <label>Machine (/hr) <NumberInput min={0} step={5} placeholder="0" aria-label="Machine rate per hour"
          value={pricing.machine_rate_per_hour} toValue={optNum} onValue={(v) => updatePricing({ machine_rate_per_hour: v })} /></label>
        <label>Setup <NumberInput min={0} step={1} placeholder="0" aria-label="Setup cost"
          value={pricing.setup_cost} toValue={(t) => optNum(t) ?? 0} onValue={(v) => updatePricing({ setup_cost: v })} /></label>
        <label>Currency <input type="text" maxLength={6} placeholder="USD" aria-label="Quote currency"
          value={pricing.currency ?? ''} onInput={(e) => updatePricing({ currency: (e.target as HTMLInputElement).value.trim() || undefined })} /></label>
      </div>
      <label class="check"><input type="checkbox" checked={!!pricing.credit_offcut}
        onChange={(e) => updatePricing({ credit_offcut: (e.target as HTMLInputElement).checked })} /> Credit reusable trailing offcut</label>
      {quote.quote.costs ? <p class="quote-totals">
        Material {quote.quote.costs.currency} {quote.quote.costs.net_material_cost.toFixed(2)}
        {quote.quote.costs.offcut_credit > 0 ? ` (offcut credit −${quote.quote.costs.offcut_credit.toFixed(2)})` : ''}
        {' · '}Machine {quote.quote.costs.machine_cost.toFixed(2)}
        {' · '}Setup {quote.quote.costs.setup_cost.toFixed(2)}
        {' · '}<strong>Total {quote.quote.costs.currency} {quote.quote.costs.total_cost.toFixed(2)}</strong>
        {quote.quote.costs.cost_per_part !== undefined ? ` (${quote.quote.costs.currency} ${quote.quote.costs.cost_per_part.toFixed(2)}/part)` : ''}
      </p> : null}
      <div class="quote-actions">
        <button type="button" onClick={() => download(`${fileStem(name, 'nestbolt')}-quote.csv`, quote.csv, 'text/csv')}>Download quote CSV</button>
        <button type="button" onClick={() => download(`${fileStem(name, 'nestbolt')}-quote.md`, quote.markdown, 'text/markdown')}>Download quote Markdown</button>
        {unit === 'in' ? <p class="hint">The quote CSV and Markdown stay metric (mm, m and cm²), as the engine writes them.</p> : null}
      </div>
    </details>
  );
}
