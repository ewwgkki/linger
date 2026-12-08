for (const u of new URLSearchParams(location.search).getAll('u')) {
  const f = document.createElement('iframe');
  f.src = '../' + u;
  document.body.append(f);
}
