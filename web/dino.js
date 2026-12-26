'use strict';

// Dino break, brought over from LAN Scout. Nothing about it is stored.

const SPRITES = {
  body: [
    "......#######.", "......##.####.", "......#######.", "......####....", "#.....######..", "#....#####....", "##..#######...",
    "###########...", "##########....", ".#########....", "..#######.....", "...#####......"],
  legs: [["...##.#.......", "......##......"], ["...#.##.......", "...##........."], ["...#..#.......", "...##.##......"]],
  duck: [
    "...........#######", "#..........##.####", "##..##############", "##############....", ".#############....", "..########.##.....", "...######........."],
  ducklegs: [["...##..#..........", ".......##........."], ["...#..##..........", "...##............."]],
  server: ["#########", "#.##.#..#", "#########", "#########", "#.##.#..#", "#########", "#########", "#.##.#..#", "#########", "#########", "#.##.#..#", "#########"],
  router: [".#.........#.", ".#.........#.", ".#.........#.", ".#.........#.", "#############", "##.#.#.######", "#############"],
  drone: [["#####...#####", "..#.......#..", "..#########..", "...##.#.##...", "....#####...."], [".###.....###.", "..#.......#..", "..#########..", "...##.#.##...", "....#####...."]],
};

const game = {
  canvas: null, hint: null,
  PX: 3, GROUND: 160, X: 36, width: 600, state: "ready", dist: 0,

  reset() {
    Object.assign(this, { y: 0, vy: 0, dist: 0, speed: 330, duck: false, things: [], gap: 500, state: "running" });
  },

  size(rowsOf) { return [rowsOf[0].length * this.PX, rowsOf.length * this.PX]; },

  dino() {
    const low = this.duck && this.y === 0, step = Math.floor(this.dist / 45) % 2;
    if (low) return [...SPRITES.duck, ...SPRITES.ducklegs[step]];
    return [...SPRITES.body, ...SPRITES.legs[this.y > 0 || this.state !== "running" ? 2 : step]];
  },

  spawn() {
    const drone = this.dist > 2500 && Math.random() < .28;
    const kind = drone ? "drone" : Math.random() < .5 ? "server" : "router";
    const thing = { kind, x: this.width + 20, lift: drone ? [6, 32][Math.floor(Math.random() * 2)] : 0, count: 1 };
    if (kind === "server" && this.dist > 1500 && Math.random() < .35) thing.count = 2;
    this.things.push(thing);
    this.gap = this.speed * (.85 + Math.random() * .9) + 60;
  },

  picture(t) { return t.kind === "drone" ? SPRITES.drone[Math.floor(this.dist / 40) % 2] : SPRITES[t.kind]; },

  step(dt) {
    this.speed = Math.min(780, this.speed + 7 * dt);
    this.dist += this.speed * dt;
    if (this.y > 0 || this.vy > 0) {
      this.vy -= (this.duck ? 5200 : 2600) * dt;
      this.y += this.vy * dt;
      if (this.y <= 0) this.y = this.vy = 0;
    }
    for (const t of this.things) t.x -= this.speed * dt;
    this.things = this.things.filter(t => t.x > -80);
    this.gap -= this.speed * dt;
    if (this.gap <= 0) this.spawn();
    // Boxes a little smaller than the pictures, so a near miss counts as a miss.
    const [w, h] = this.size(this.dino()), edge = 6;
    for (const t of this.things) {
      const [tw, th] = this.size(this.picture(t));
      if (t.x + tw * t.count - edge > this.X && t.x + edge < this.X + w - edge &&
          this.y + edge < t.lift + th && this.y + h - 2 > t.lift) {
        this.state = "over";
        this.ended = performance.now();
      }
    }
  },

  jump() {
    if (this.state === "running") {
      if (this.y === 0) this.vy = 760;
      return;
    }
    if (this.state === "over" && performance.now() - this.ended < 400) return; // a late jump is no restart
    this.state === "paused" ? this.state = "running" : this.reset();
    this.run();
  },

  release() { if (this.vy > 330) this.vy = 330; }, // a short press makes a low jump

  pause() {
    this.duck = false;
    if (this.state === "running") this.state = "paused";
  },

  run() {
    this.hint.textContent = GAME_KEYS;
    cancelAnimationFrame(this.frame);
    let last = performance.now(), left = 0;
    const tick = now => {
      if (!this.canvas.isConnected) return this.pause(); // another page was opened
      // Small fixed steps, so the game plays the same on every screen.
      left += Math.min(.1, Math.max(0, (now - last) / 1000));
      last = now;
      for (; left >= 1 / 120 && this.state === "running"; left -= 1 / 120) this.step(1 / 120);
      this.draw();
      if (this.state === "running") this.frame = requestAnimationFrame(tick);
      else if (this.state === "over") this.hint.textContent = `Game over at ${this.score()} points. Press Space or tap to play again.`;
    };
    this.frame = requestAnimationFrame(tick);
  },

  score() { return Math.floor(this.dist / 50); },

  sprite(c, rowsOf, x, bottom) {
    const top = bottom - rowsOf.length * this.PX;
    rowsOf.forEach((line, r) => {
      for (const run of line.matchAll(/#+/g)) {
        c.fillRect(Math.round(x) + run.index * this.PX, Math.round(top) + r * this.PX, run[0].length * this.PX, this.PX);
      }
    });
  },

  draw() {
    const canvas = this.canvas, c = canvas.getContext("2d"), scale = devicePixelRatio || 1;
    this.width = canvas.clientWidth;
    const w = Math.round(this.width * scale), h = Math.round(190 * scale);
    if (canvas.width !== w || canvas.height !== h) Object.assign(canvas, { width: w, height: h });
    c.setTransform(scale, 0, 0, scale, 0, 0);
    c.clearRect(0, 0, this.width, 190);
    c.fillStyle = this.colors.line;
    c.fillRect(0, this.GROUND, this.width, 2);
    for (let i = 0; i < this.width / 46 + 1; i++) {
      c.fillRect(i * 46 - this.dist % 46, this.GROUND + 8 + i * 7 % 3 * 5, 10, 2);
    }
    for (const t of this.things || []) {
      c.fillStyle = t.kind === "drone" ? this.colors.warn : this.colors.soft;
      const picture = this.picture(t);
      for (let i = 0; i < t.count; i++) this.sprite(c, picture, t.x + i * this.size(picture)[0], this.GROUND - t.lift);
    }
    c.fillStyle = this.colors.accent;
    this.sprite(c, this.dino(), this.X, this.GROUND - (this.y || 0));
    c.fillStyle = this.colors.soft;
    c.font = "600 16px " + this.colors.mono;
    c.textAlign = "right";
    c.fillText(String(this.score()).padStart(5, "0"), this.width - 20, 30);
    const title = { ready: "Press Space or click to start", paused: "Paused. Press Space or click to go on", over: "Game over" }[this.state];
    if (title) {
      c.fillStyle = this.colors.ink;
      c.font = "600 18px system-ui, sans-serif";
      c.textAlign = "center";
      c.fillText(title, this.width / 2, 66);
    }
  },

  // A canvas can't use the page's colour variables directly, so let the browser work them out.
  readColors() {
    const probe = document.body.appendChild(h("i"));
    this.colors = { mono: "ui-monospace, Consolas, monospace" };
    for (const name of ["accent", "warn", "soft", "line", "ink"]) {
      probe.style.color = `var(--${name})`;
      this.colors[name] = getComputedStyle(probe).color;
    }
    probe.remove();
    this.draw();
  },
};

const GAME_KEYS = "Space or ↑ jumps, ↓ ducks. On a touch screen, tap to jump.";
const JUMP = ["Space", "ArrowUp", "KeyW"], DUCK = ["ArrowDown", "KeyS"];

/** The game's page. A game left halfway waits there, paused. */
function gamePage() {
  if (!game.canvas) {
    game.hint = h("p", { class: "soft" }, GAME_KEYS);
    game.canvas = h("canvas", {
      class: "dino", tabindex: 0, role: "img", "aria-label": "Dino game: jump over servers and duck under drones",
      onkeydown: e => {
        if (e.ctrlKey || e.altKey || e.metaKey || ![...JUMP, ...DUCK].includes(e.code)) return;
        e.preventDefault(); // no scrolling while playing
        if (DUCK.includes(e.code)) game.duck = true;
        else if (!e.repeat) game.jump();
      },
      onkeyup: e => {
        if (DUCK.includes(e.code)) game.duck = false;
        if (JUMP.includes(e.code)) game.release();
      },
      onpointerdown: () => game.jump(),
      onpointerup: () => game.release(),
      onblur: () => game.pause(),
    });
    document.addEventListener("visibilitychange", () => { if (document.hidden) game.pause(); });
    matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => game.readColors());
    new ResizeObserver(() => { if (game.state !== "running") game.draw(); }).observe(game.canvas);
    game.readColors();
  }
  setTimeout(() => game.canvas.focus({ preventScroll: true }));
  return [pageHead("Dino break"), h("div", { class: "body" }, game.hint, game.canvas)];
}
