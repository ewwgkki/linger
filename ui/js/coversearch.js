// Desktop: find a song's cover online by hand (or put its own back). Pictures are kept by Linger;
// music files are never changed. The phone has the same in a sheet (m/finder.js).
import { t } from './i18n.js';
import { api } from './api.js';
import { esc, coverUrl } from './util.js';
import { toast } from './settings.js';
import { albumMates, coverTargets, uniqueCovers, coverArgs } from './covermodel.js';

const $ = (id) => document.getElementById(id);
let ctx = null, wired = false;
let mates = [], hits = [], seq = 0, busy = false;

const say = (msg, bad = false) => {
  $('cvsmsg').textContent = msg;
  $('cvsmsg').hidden = !msg;
  $('cvsmsg').classList.toggle('bad', bad);
};
const errText = (e) => {
  const k = String((e && e.message) || e);
  return t(k.startsWith('cover.') ? k : 'cover.netError');
};
const sourceName = (s) => (s === 'netease' || s === 'itunes' ? t(`cover.src.${s}`) : s);

function show() {
  $('cvsresults').innerHTML = hits.map((h, i) => `<button type="button" class="cvs-item" data-i="${i}">
    <img src="${esc(h.preview)}" alt=""><b>${esc(h.album || h.title)}</b><small>${esc([h.artist, sourceName(h.source)].filter(Boolean).join(' · '))}</small>
  </button>`).join('');
}

async function search() {
  const me = ++seq;
  hits = []; show(); say(t('cover.searching'));
  let found;
  try { found = await api.invoke('cover_search', coverArgs($('cvstitle').value, $('cvsartist').value)); } catch (e) { if (me === seq) say(errText(e), true); return; }
  if (me !== seq || !$('coverdlg').open) return;
  hits = uniqueCovers(found);
  show();
  say(hits.length ? '' : t('cover.noResults'));
}

async function apply(run) {
  if (busy) return;
  busy = true;
  for (const b of $('coverdlg').querySelectorAll('.cvs-item, #cvsreset')) b.disabled = true;
  try {
    const msg = await run();
    $('coverdlg').close();
    await ctx.reloadLibrary();
    toast(msg, { icon: 'check', autoHide: 3000 });
  } catch (e) {
    say(errText(e), true);
  } finally {
    busy = false;
    for (const b of $('coverdlg').querySelectorAll('.cvs-item, #cvsreset')) b.disabled = false;
  }
}

function wire() {
  wired = true;
  $('cvsform').addEventListener('submit', (e) => { e.preventDefault(); search(); });
  $('cvsx').onclick = () => $('coverdlg').close();
  $('cvsresults').addEventListener('click', (e) => {
    const b = e.target.closest('[data-i]');
    const h = b && hits[+b.dataset.i];
    if (!h) return;
    const ids = coverTargets(mates, $('cvsall').checked && mates.length > 1);
    say(t('cover.applying'));
    apply(() => api.invoke('cover_choose', { ids, source: h.source, url: h.url })
      .then(() => (ids.length > 1 ? t('cover.doneMany', { n: ids.length }) : t('cover.done'))));
  });
  $('cvsreset').onclick = () => apply(() => api.invoke('cover_reset', { ids: mates.map((x) => x.id) }).then(() => t('cover.resetDone')));
  $('coverdlg').addEventListener('close', () => { seq++; hits = []; $('cvsresults').textContent = ''; say(''); });
}

/** Opens the dialog for song `s` without searching; `c` is the app context (library, reloadLibrary). */
export function openCoverSearch(s, c) {
  if (!s) return;
  ctx = c;
  if (!wired) wire();
  mates = albumMates(ctx.lib.songs, s);
  const url = coverUrl(s);
  $('cvsnow').innerHTML = url ? `<img src="${esc(url)}" alt="">` : '';
  $('cvssong').textContent = [s.t, s.a, s.b].filter(Boolean).join(' · ');
  $('cvstitle').value = s.b || s.t;
  $('cvsartist').value = s.a || '';
  $('cvsallrow').hidden = mates.length < 2;
  $('cvsall').checked = true;
  $('cvsalltext').textContent = mates.length > 1 ? t('cover.wholeAlbum', { album: s.b, n: mates.length }) : '';
  $('cvsreset').hidden = !mates.some((x) => x.pc === 4);
  const d = $('coverdlg');
  if (!d.open) d.showModal();
  // no search until Search is pressed: the user often fixes the title or artist first (same as the phone)
  seq++; hits = []; show(); say('');
  $('cvstitle').focus();
}
