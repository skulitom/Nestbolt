/** The same page in English. */
function englishAddress(): string {
  const address = new URL(location.href);
  address.searchParams.delete('lang');
  return address.href;
}

/** Above the Chinese page while its words are being checked: people cut by them. The links open beside the work on screen. */
export const TranslationNote = () => document.documentElement.lang !== 'zh-CN' ? null : <strong class="translation-note">
  中文预览版：译文尚未经母语人员全部核对，切割前请以图形和尺寸为准。
  <a href="https://github.com/skulitom/Nestbolt/issues/150" target="_blank" rel="noreferrer">指出错误</a>{' '}
  <a href={englishAddress()} target="_blank" rel="noreferrer" lang="en">English</a>
</strong>;
