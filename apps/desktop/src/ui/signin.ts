// Sign-in screen: backend URL + browser device flow (and dev fixture flow).

import type { App } from "../app";
import { brandMark, icon } from "../icons";
import { esc } from "../utils";

export function renderSignin(app: App): string {
  const auth = app.auth;
  const flow = auth.flow;
  const busy = app.signingIn || (auth.connecting && !flow);
  const error = app.signinError ?? auth.error;
  const url = app.signinUrlDraft || auth.backend_url || "";
  const content = flow
    ? `<div class="signin-flow">
        <span class="flow-kicker">${icon("key", "", 15)} Sign in with Spotify</span>
        <h1 class="signin-title">Finish in your browser.</h1>
        <p class="signin-copy">Open the sign-in page and approve Harmonia with your Spotify account. This window will continue on its own.</p>
        <button type="button" class="btn btn-primary btn-wide" data-action="signin:open">${icon("external", "", 17)} Open sign-in page</button>
        <div class="flow-code-box">
          <span>Code shown on the page</span>
          <strong>${esc(flow.user_code)}</strong>
          <button type="button" class="btn btn-ghost btn-sm" data-action="signin:copycode">${icon("copy", "", 15)} Copy code</button>
        </div>
        <div class="flow-waiting"><span class="spinner"></span> Waiting for you to finish in the browser…</div>
        <button type="button" class="btn btn-ghost" data-action="signin:cancel">Cancel sign-in</button>
      </div>`
    : `<div class="signin-form-wrap">
        <span class="flow-kicker">${icon("waveform", "", 15)} Harmonia account</span>
        <h1 class="signin-title">Sign in to Harmonia.</h1>
        <p class="signin-copy">Use your Spotify account to bring your library, queue and devices into one place. Your Spotify password is only ever entered on Spotify's page.</p>
        <form id="signin-form" data-form="signin" class="form-grid signin-form" novalidate>
          <label class="form-field" for="signin-url">
            <span>Backend URL</span>
            <input id="signin-url" name="backend_url" type="url" inputmode="url" autocomplete="url" spellcheck="false" placeholder="https://music.example.com" value="${esc(url)}" ${busy ? "disabled" : ""} />
            <small>Use your deployed Harmonia backend, or http://127.0.0.1:8787 while developing on this PC.</small>
          </label>
          ${error ? `<p class="form-error" role="alert">${icon("alert", "", 15)} ${esc(error)}</p>` : ""}
          <button type="submit" class="btn btn-primary btn-wide" ${busy ? "disabled" : ""}>${busy ? `<span class="spinner spinner-light"></span> Starting sign-in…` : `Continue with Spotify ${icon("arrowRight", "", 17)}`}</button>
        </form>
        <div class="signin-requirements">
          <div>${icon("check", "", 15)}<span>Spotify Premium, required by Soloist and personal developer apps.</span></div>
          <div>${icon("check", "", 15)}<span>Your own Spotify developer app (Personal tier, up to five listeners).</span></div>
          <div>${icon("check", "", 15)}<span>Your own Spotify Soloist build, downloaded from Spotify.</span></div>
        </div>
      </div>`;

  return `<div class="signin-screen">
    <div class="signin-atmosphere" aria-hidden="true">
      <div class="signin-rings"><i></i><i></i><i></i><span class="signin-orb"></span></div>
      <div class="signin-wave w1"></div>
      <div class="signin-wave w2"></div>
      <div class="signin-wave w3"></div>
    </div>
    <section class="signin-left">
      <div class="signin-brand">${brandMark(38)}<span>Harmonia</span></div>
      <div class="signin-pitch">
        <span class="signin-eyebrow">Tide-line instrument</span>
        <h2>Your music,<br/>in full colour.</h2>
        <p>A native Windows player for Spotify Soloist, a live audio-reactive stage, and a pocket remote for your iPhone.</p>
      </div>
      <div class="signin-foot">Built on Spotify Soloist and the Spotify Web API. Not affiliated with Spotify.</div>
    </section>
    <section class="signin-panel" aria-label="Sign in">${content}</section>
    <div id="toast-root" class="toast-root" aria-live="polite"></div>
  </div>`;
}
