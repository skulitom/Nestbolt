export function Brand({ title }: { title: string }) {
  return <div class="brand">
    <svg width="32" height="32" viewBox="0 0 32 32" fill="currentColor" aria-hidden="true">
      <path d="M2 2h19v8H10v11H2zM30 30H11v-8h11V11h8z"/><rect x="12" y="12" width="8" height="8" rx="1"/>
    </svg>
    Nestbolt <span>{title}</span>
  </div>;
}
