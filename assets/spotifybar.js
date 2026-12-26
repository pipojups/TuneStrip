// Расширение Spicetify: связывает Spotify с полоской TuneStrip (раньше SpotifyBar)
(async function spotifyBar() {
  while (!Spicetify?.Player?.data || !Spicetify?.Player?.getVolume) {
    await new Promise(r => setTimeout(r, 500));
  }
  const P = Spicetify.Player;
  while (true) {
    try {
      const item = P.data?.item;
      const res = await fetch("http://127.0.0.1:8787/", {
        method: "POST",
        body: JSON.stringify({
          title: item?.name || "",
          artist: (item?.artists || []).map(a => a?.name).filter(Boolean).join(", "),
          image: item?.metadata?.image_url || item?.album?.images?.[0]?.url || "",
          playing: P.isPlaying(),
          position: Math.round(P.getProgress()),
          duration: Math.round(P.getDuration()),
          volume: Math.round(P.getVolume() * 100)
        })
      });
      // полоска держит запрос до полсекунды, поэтому цикл не молотит впустую
      for (const [cmd, value] of await res.json()) {
        if (cmd === "volume") P.setVolume(value / 100);
        if (cmd === "seek") P.seek(value);
        if (cmd === "next") P.next();
        if (cmd === "previous") P.back();
        if (cmd === "toggle") P.togglePlay();
      }
    } catch (e) {
      await new Promise(r => setTimeout(r, 2000));
    }
  }
})();
