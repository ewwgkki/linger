// On Android, Linger uses the phone interface (mobile.html). A classic script in <head>, so the
// desktop interface never starts there. Previews with the mock backend (?mock) stay on the page.
if (/Android/i.test(navigator.userAgent) && !/[?&]mock\b/.test(location.search)) location.replace('mobile.html');
