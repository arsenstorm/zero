import { useCallback, useState } from "react";
import { inApp } from "../lib/app-shell";
import {
  type Appearance,
  appearanceOf,
  appearances,
  setAppearance,
} from "../lib/appearance";
import { mac, shortcutKeys } from "../lib/keys";
import {
  type PausedSend,
  pausedSend,
  pausedSends,
  setPausedSend,
} from "../lib/message";
import {
  type OpensIn,
  opensIn,
  type Service,
  services,
  setOpensIn,
  useOpenLinks,
} from "../lib/open-with";
import { restartRefused } from "../lib/settings";
import { type SettingId, setting, shortcutGroups } from "../lib/settings-index";
import { setSuggestsFiles, suggestsFiles } from "../lib/suggest";
import { withKeys } from "../lib/with-keys";
import { zero } from "../lib/zero";
import {
  Choice,
  Frame,
  Row,
  Section,
  Switch,
  TextSetting,
  useSettings,
} from "./settings";
import { control } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// Settings › General: how this browser shows Zero, where its tasks open, and Zero's restart.
// The guard's own reload past every cache (public/guard.js: the console's /refresh, else a fresh address).
const freshPage = () =>
  window.zeroGuard ? window.zeroGuard.reload() : location.reload();

export function GeneralSettings() {
  const { settings, error, change, retry } = useSettings();
  const [appearance, setChosen] = useState<Appearance>(appearanceOf);
  const [files, setFiles] = useState(suggestsFiles);
  const suggestFiles = useCallback((on: boolean) => {
    setSuggestsFiles(on);
    setFiles(on);
  }, []);
  const [paused, setPaused] = useState(pausedSend);
  const savePaused = useCallback((choice: PausedSend) => {
    setPausedSend(choice);
    setPaused(choice);
  }, []);
  const [restarting, setRestarting] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const choose = useCallback((a: Appearance) => {
    setAppearance(a);
    setChosen(a);
  }, []);
  const saveTerminal = useCallback(
    (terminal: string) => change({ terminal }),
    [change]
  );
  const restart = useCallback(() => {
    setRestarting(true);
    setRefused(null);
    zero
      .restart()
      .catch((e) => setRefused(restartRefused(e)))
      .finally(() => setRestarting(false));
  }, []);
  return (
    <Frame
      error={error ?? refused}
      retry={error ? retry : undefined}
      title="General"
    >
      <Section title="Appearance">
        <Row setting="theme">
          <Choice
            choices={appearances}
            label={setting("theme").title}
            onChange={choose}
            value={appearance}
          />
        </Row>
      </Section>
      {/* iOS opens a service's links in its app already. */}
      {inApp ? null : <OpenLinks />}
      {!retry && (
        <Skeleton data={settings} label="Loading the settings" sample={{}}>
          {(loaded) => (
            <Section title="Tasks">
              <Row setting="terminalApp">
                <TextSetting
                  kept={loaded.terminal ?? ""}
                  label={setting("terminalApp").title}
                  placeholder={loaded.terminalApp}
                  save={saveTerminal}
                />
              </Row>
              <Row setting="suggestFiles">
                <Switch
                  label={setting("suggestFiles").title}
                  on={files}
                  onChange={suggestFiles}
                />
              </Row>
              <Row setting="pausedSend">
                <Choice
                  choices={pausedSends}
                  label={setting("pausedSend").title}
                  onChange={savePaused}
                  value={paused}
                />
              </Row>
            </Section>
          )}
        </Skeleton>
      )}
      {/* The Mac restarts zerod from Settings › General's Health, at once: here, zerod, on the same port. */}
      <Section title="Health">
        <Row setting="restart">
          <button
            className={control}
            disabled={restarting}
            onClick={restart}
            type="button"
          >
            Restart
          </button>
        </Row>
        <Row setting="freshPage">
          <button className={control} onClick={freshPage} type="button">
            Clear cache and reload
          </button>
        </Row>
      </Section>
    </Frame>
  );
}

// Where each service's links open on this device: the browser, or its app.
function OpenLinks() {
  useOpenLinks();
  return (
    <Section title="Open links">
      <Row setting="openLinear">
        <OpenWith id="openLinear" service="linear" />
      </Row>
      <Row setting="openSlack">
        <OpenWith id="openSlack" service="slack" />
      </Row>
      <Row setting="openGitHub">
        <OpenWith id="openGitHub" service="github" />
      </Row>
    </Section>
  );
}

function OpenWith({ service, id }: { service: Service; id: SettingId }) {
  const choose = useCallback(
    (where: OpensIn) => setOpensIn(service, where),
    [service]
  );
  return (
    <Choice
      choices={[
        ["Browser", "browser"],
        [services[service].choice, "app"],
      ]}
      label={setting(id).title}
      onChange={choose}
      value={opensIn(service)}
    />
  );
}

// Settings › Keyboard shortcuts: the keys from where they're bound (lib/keys.ts, the pads' formatting table).
export function ShortcutsSettings() {
  return (
    <Frame title="Keyboard shortcuts">
      {shortcutGroups.map(([section, list]) => (
        <Section key={section} title={section}>
          {list.map((s) => (
            <Row key={s.does} title={s.does}>
              <span className="flex shrink-0 gap-1">
                <span className="sr-only">
                  {shortcutKeys(s).join(mac ? " " : "+")}
                </span>
                {withKeys(shortcutKeys(s)).map(({ key, item: k }) => (
                  <kbd
                    aria-hidden
                    className="bg-well text-ink min-w-6 rounded-md px-1.5 py-0.5 text-center font-sans text-xs font-medium"
                    key={key}
                  >
                    {k}
                  </kbd>
                ))}
              </span>
            </Row>
          ))}
        </Section>
      ))}
    </Frame>
  );
}
