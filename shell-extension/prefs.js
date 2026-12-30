// Which models do the work (`~/.config/computer-dive/settings.json`). Everything else in that file stays as it is.
import Adw from 'gi://Adw';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Gio from 'gi://Gio';
import Gtk from 'gi://Gtk';
import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

const PROVIDERS = ['', 'claude', 'codex', 'gemini', 'openai'];
const PROVIDER_LABELS = ['Default', 'Claude', 'ChatGPT', 'Gemini', 'Own server'];

const EFFORTS = ['', 'low', 'medium', 'high', 'max'];
const EFFORT_LABELS = ['Default', 'Low', 'Medium', 'High', 'Max'];

// Claude's CLI can't list its models; these are the ones in core/src/engine/claude.rs.
const CLAUDE_MODELS = [
    {id: 'claude-sonnet-5-6', label: 'Sonnet 5.6'},
    {id: 'claude-opus-5-6', label: 'Opus 5.6'},
    {id: 'claude-haiku-5-5', label: 'Haiku 5.5'},
    {id: 'claude-fable-5-2', label: 'Fable 5.2'},
];

const DEFAULT_OPENAI_URL = 'http://localhost:11434/v1';

const JOBS = [
    {key: 'brain', title: 'Main model'},
    {key: 'listener', title: 'Listener'},
    {key: 'lookout', title: 'Lookout'},
    {key: 'coach', title: 'Coach'},
];

function settingsPath() {
    const base = GLib.getenv('XDG_CONFIG_HOME') || GLib.build_filenamev([GLib.get_home_dir(), '.config']);
    return GLib.build_filenamev([base, 'computer-dive', 'settings.json']);
}

function readSettings() {
    const path = settingsPath();
    try {
        const [ok, bytes] = GLib.file_get_contents(path);
        if (!ok)
            return {};
        const text = new TextDecoder().decode(bytes);
        const data = JSON.parse(text);
        return data && typeof data === 'object' && !Array.isArray(data) ? data : {};
    } catch (err) {
        // One that was written by hand and has a slip in it isn't lost when this window saves.
        if (GLib.file_test(path, GLib.FileTest.EXISTS)) {
            logError(err, 'computer-dive prefs');
            Gio.File.new_for_path(path).copy(Gio.File.new_for_path(`${path}.broken`), Gio.FileCopyFlags.OVERWRITE, null, null);
        }
        return {};
    }
}

function writeSettings(data) {
    const path = settingsPath();
    const dir = GLib.path_get_dirname(path);
    GLib.mkdir_with_parents(dir, 0o700);
    const tmp = `${path}.tmp`;
    const content = `${JSON.stringify(data, null, 2)}\n`;
    GLib.file_set_contents(tmp, content);
    const tmpFile = Gio.File.new_for_path(tmp);
    const dstFile = Gio.File.new_for_path(path);
    tmpFile.move(dstFile, Gio.FileCopyFlags.OVERWRITE, null, null);
}

/** @param {string[]} list @param {string} value */
function indexOf(list, value) {
    const idx = list.indexOf(value ?? '');
    return idx >= 0 ? idx : 0;
}

/** Builds clean section JSON or returns null when empty. */
function cleanSection(section) {
    const out = {};
    for (const key of ['provider', 'model', 'effort', 'url', 'key_env']) {
        const val = (section[key] ?? '').trim();
        if (val)
            out[key] = val;
    }
    return Object.keys(out).length ? out : null;
}

/**
 * Runs a command asynchronously and resolves with stdout.
 * @param {string[]} argv
 * @returns {Promise<{ok: boolean, stdout: string, stderr: string}>}
 */
function runCommand(argv) {
    return new Promise(resolve => {
        try {
            const proc = Gio.Subprocess.new(argv, Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_PIPE);
            proc.communicate_utf8_async(null, null, (p, res) => {
                try {
                    const [, stdout, stderr] = p.communicate_utf8_finish(res);
                    resolve({ok: p.get_successful(), stdout: stdout ?? '', stderr: stderr ?? ''});
                } catch (err) {
                    resolve({ok: false, stdout: '', stderr: String(err)});
                }
            });
        } catch (err) {
            resolve({ok: false, stdout: '', stderr: String(err)});
        }
    });
}

/** Parses `agy models` output (`id\tLabel`). */
function parseGeminiModels(stdout) {
    return stdout
        .split('\n')
        .map(line => line.split('\t'))
        .filter(parts => parts.length >= 2 && parts[0].trim())
        .map(parts => ({id: parts[0].trim(), label: parts[1].trim() || parts[0].trim()}));
}

/** Parses `codex debug models` JSON output. */
function parseCodexModels(stdout) {
    try {
        const json = JSON.parse(stdout);
        const list = Array.isArray(json?.models) ? json.models : (Array.isArray(json?.data) ? json.data : []);
        return list
            .map(m => ({id: String(m?.slug ?? m?.id ?? '').trim(), label: String(m?.display_name ?? m?.name ?? m?.slug ?? m?.id ?? '').trim()}))
            .filter(m => m.id);
    } catch {
        return [];
    }
}

/** Parses OpenAI-compatible `/models` JSON output. */
function parseOpenaiModels(stdout) {
    try {
        const json = JSON.parse(stdout);
        const list = Array.isArray(json?.data) ? json.data : [];
        return list
            .map(m => String(m?.id ?? '').trim())
            .filter(Boolean)
            .map(id => ({id, label: id}));
    } catch {
        return [];
    }
}

/**
 * The models of a provider, as its CLI or server lists them.
 * @param {string} provider
 * @param {string} url
 * @returns {Promise<{id: string, label: string}[]>}
 */
async function modelsOf(provider, url) {
    if (provider === 'claude')
        return CLAUDE_MODELS;
    if (provider === 'gemini')
        return parseGeminiModels((await runCommand(['agy', 'models'])).stdout);
    if (provider === 'codex')
        return parseCodexModels((await runCommand(['codex', 'debug', 'models'])).stdout);
    if (provider === 'openai') {
        const base = (url || DEFAULT_OPENAI_URL).replace(/\/+$/, '');
        return parseOpenaiModels((await runCommand(['curl', '-fsS', '--max-time', '5', `${base}/models`])).stdout);
    }
    return [];
}

/**
 * Provider, model and thinking for one job, each to choose from a list; what a server of one's own needs shows only for that.
 * @param {string} title
 * @param {Record<string, any>} saved
 * @param {Map<string, Promise<{id: string, label: string}[]>>} cache
 * @param {(section: Record<string, string>) => void} onChange
 */
function jobGroup(title, saved, cache, onChange) {
    const state = Object.fromEntries(['provider', 'model', 'effort', 'url', 'key_env'].map(k => [k, String(saved?.[k] ?? '')]));
    // A model that was set by hand without its provider.
    if (!state.provider && /^(claude|sonnet|opus|haiku|fable)/.test(state.model))
        state.provider = 'claude';
    const changed = () => onChange({...state});

    const provider = new Adw.ComboRow({title: 'Provider', model: Gtk.StringList.new(PROVIDER_LABELS), selected: indexOf(PROVIDERS, state.provider)});
    const model = new Adw.ComboRow({title: 'Model', model: Gtk.StringList.new(['Default'])});
    const effort = new Adw.ComboRow({title: 'Thinking', model: Gtk.StringList.new(EFFORT_LABELS), selected: indexOf(EFFORTS, state.effort)});
    const url = new Adw.EntryRow({title: 'Server address', text: state.url});
    const key = new Adw.EntryRow({title: 'Variable that holds the key', text: state.key_env});

    let ids = [''], filling = false, asked = 0;
    const fill = models => {
        const all = [{id: '', label: 'Default'}, ...models];
        if (state.model && !all.some(m => m.id === state.model))
            all.push({id: state.model, label: state.model});
        filling = true;
        ids = all.map(m => m.id);
        model.set_model(Gtk.StringList.new(all.map(m => m.label)));
        model.set_selected(indexOf(ids, state.model));
        filling = false;
    };
    const load = async () => {
        url.visible = key.visible = state.provider === 'openai';
        model.sensitive = state.provider !== '';
        const mine = ++asked, of = `${state.provider}|${state.provider === 'openai' ? state.url.trim() : ''}`;
        fill([]);
        if (!cache.has(of))
            cache.set(of, modelsOf(state.provider, state.url.trim()));
        const models = await cache.get(of);
        // Another provider may have been chosen meanwhile.
        if (mine === asked)
            fill(models);
    };

    provider.connect('notify::selected', () => {
        state.provider = PROVIDERS[provider.selected] ?? '';
        state.model = '';
        changed();
        load();
    });
    model.connect('notify::selected', () => {
        if (filling)
            return;
        state.model = ids[model.selected] ?? '';
        changed();
    });
    effort.connect('notify::selected', () => {
        state.effort = EFFORTS[effort.selected] ?? '';
        changed();
    });
    url.connect('changed', () => {
        state.url = url.get_text();
        changed();
    });
    url.connect('entry-activated', load);
    key.connect('changed', () => {
        state.key_env = key.get_text();
        changed();
    });

    const group = new Adw.PreferencesGroup({title});
    for (const row of [provider, model, effort, url, key])
        group.add(row);
    load();
    return group;
}

export default class ComputerDivePreferences extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        window.set_title('Computer Dive');
        const data = readSettings(), cache = new Map();
        // What is chosen for each job, also while the switch says that none of it counts.
        const chosen = Object.fromEntries(JOBS.map(j => [j.key, cleanSection(data[j.key] ?? {})]));

        let told = false;
        const save = () => {
            const before = JSON.stringify(data);
            for (const {key} of JOBS) {
                if (!usual.active && chosen[key])
                    data[key] = chosen[key];
                else
                    delete data[key];
            }
            if (JSON.stringify(data) === before)
                return;
            try {
                writeSettings(data);
            } catch (err) {
                logError(err, 'computer-dive prefs');
                return;
            }
            if (!told)
                window.add_toast(new Adw.Toast({title: 'Used from the next start of Computer Dive'}));
            told = true;
        };

        const page = new Adw.PreferencesPage();
        const top = new Adw.PreferencesGroup();
        const usual = new Adw.SwitchRow({title: 'Default', active: !JOBS.some(j => chosen[j.key])});
        top.add(usual);
        page.add(top);
        const groups = JOBS.map(({key, title}) => jobGroup(title, chosen[key] ?? {}, cache, section => {
            chosen[key] = cleanSection(section);
            save();
        }));
        for (const g of groups) {
            page.add(g);
            usual.bind_property('active', g, 'visible', GObject.BindingFlags.SYNC_CREATE | GObject.BindingFlags.INVERT_BOOLEAN);
        }
        usual.connect('notify::active', save);
        window.add(page);
    }
}
