// Preferences for Computer Dive's LLM provider models (`~/.config/computer-dive/settings.json`).
// Leaves local STT/TTS/VAD/sound/gate models and unrelated settings.json keys untouched.
import Adw from 'gi://Adw';
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Gtk from 'gi://Gtk';
import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';

const PROVIDERS = ['', 'claude', 'codex', 'gemini', 'openai'];
const PROVIDER_LABELS = ['Default (auto)', 'Claude', 'Codex / OpenAI', 'Gemini / Antigravity', 'OpenAI-compatible server'];

const EFFORTS = ['', 'low', 'medium', 'high', 'max'];
const EFFORT_LABELS = ['Default', 'Low', 'Medium', 'High', 'Max'];

// Claude CLI has no model-list command; matches core/src/engine/claude.rs.
const CLAUDE_MODELS = [
    'claude-sonnet-5-6',
    'claude-opus-5-6',
    'claude-haiku-5-5',
    'claude-fable-5-2',
];

const DEFAULT_OPENAI_URL = 'http://localhost:11434/v1';

const ROLES = [
    {
        key: 'listener',
        title: 'Listener (Ear)',
        subtitle: 'Decides whether speech is meant for Computer Dive (default: sonnet, low)',
    },
    {
        key: 'lookout',
        title: 'Lookout',
        subtitle: 'Gives brief status updates during longer jobs (default: haiku, low)',
    },
    {
        key: 'coach',
        title: 'Coach',
        subtitle: 'Reviews finished/failed jobs for corrections and skill learning (default: sonnet, medium)',
    },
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
    } catch {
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
 * Queries the CLI or server for models exposed to the user.
 * @param {string} provider
 * @param {string} url
 * @returns {Promise<{models: {id: string, label: string}[], note: string}>}
 */
async function fetchModelsForProvider(provider, url) {
    if (provider === '' || provider === 'claude') {
        return {
            models: CLAUDE_MODELS.map(id => ({id, label: id})),
            note: 'Claude CLI exposes no list command; showing supported models.',
        };
    }
    if (provider === 'gemini') {
        const res = await runCommand(['agy', 'models']);
        const models = parseGeminiModels(res.stdout);
        return models.length
            ? {models, note: `${models.length} model(s) from agy models`}
            : {models: [], note: res.ok ? 'No models returned by agy models.' : 'Could not run `agy models`.'};
    }
    if (provider === 'codex') {
        const res = await runCommand(['codex', 'debug', 'models']);
        const models = parseCodexModels(res.stdout);
        return models.length
            ? {models, note: `${models.length} model(s) from codex debug models`}
            : {models: [], note: res.ok ? 'No models returned by codex debug models.' : 'Could not run `codex debug models`.'};
    }
    if (provider === 'openai') {
        const base = (url || DEFAULT_OPENAI_URL).replace(/\/+$/, '');
        const res = await runCommand(['curl', '-fsS', '--max-time', '5', `${base}/models`]);
        const models = parseOpenaiModels(res.stdout);
        return models.length
            ? {models, note: `${models.length} model(s) from ${base}/models`}
            : {models: [], note: `Could not load models from ${base}/models.`};
    }
    return {models: [], note: ''};
}

/**
 * Populates provider, live model dropdown, effort, and optional OpenAI-compatible fields into a container.
 * @param {any} container an Adw.PreferencesGroup or Adw.ExpanderRow
 * @param {boolean} isExpander
 * @param {Record<string, any>} initial
 * @param {Map<string, Promise<{models: {id: string, label: string}[], note: string}>>} cache
 * @param {(section: Record<string, string>) => void} onChange
 */
function addRoleControls(container, isExpander, initial, cache, onChange) {
    const add = row => isExpander ? container.add_row(row) : container.add(row);
    const state = {
        provider: String(initial?.provider ?? ''),
        model: String(initial?.model ?? ''),
        effort: String(initial?.effort ?? ''),
        url: String(initial?.url ?? ''),
        key_env: String(initial?.key_env ?? ''),
    };

    const providerRow = new Adw.ComboRow({
        title: 'Provider',
        model: Gtk.StringList.new(PROVIDER_LABELS),
        selected: indexOf(PROVIDERS, state.provider),
    });
    const refreshBtn = new Gtk.Button({
        icon_name: 'view-refresh-symbolic',
        valign: Gtk.Align.CENTER,
        tooltip_text: 'Refresh models from CLI/server',
        css_classes: ['flat'],
    });
    let modelIds = [''];
    const modelRow = new Adw.ComboRow({
        title: 'Model',
        model: Gtk.StringList.new(['Default']),
        selected: 0,
    });
    modelRow.add_suffix(refreshBtn);

    const effortRow = new Adw.ComboRow({
        title: 'Thinking effort',
        model: Gtk.StringList.new(EFFORT_LABELS),
        selected: indexOf(EFFORTS, state.effort),
    });
    const urlRow = new Adw.EntryRow({
        title: 'Server URL (optional)',
        text: state.url,
    });
    const keyEnvRow = new Adw.EntryRow({
        title: 'API key env var (optional)',
        text: state.key_env,
    });

    const syncVisibility = () => {
        const isOpenai = state.provider === 'openai';
        urlRow.visible = isOpenai;
        keyEnvRow.visible = isOpenai;
    };
    syncVisibility();

    let updatingModels = false;
    let loadSeq = 0;

    const applyModelOptions = (models, note) => {
        updatingModels = true;
        try {
            const ids = [''];
            const labels = ['Default'];
            for (const m of models) {
                if (!ids.includes(m.id)) {
                    ids.push(m.id);
                    labels.push(m.label && m.label !== m.id ? `${m.label} (${m.id})` : m.id);
                }
            }
            if (state.model && !ids.includes(state.model)) {
                ids.push(state.model);
                labels.push(`${state.model} (saved)`);
            }
            modelIds = ids;
            modelRow.set_model(Gtk.StringList.new(labels));
            modelRow.set_selected(indexOf(modelIds, state.model));
            modelRow.set_subtitle(note);
        } finally {
            updatingModels = false;
        }
    };

    const loadModels = (force = false) => {
        const seq = ++loadSeq;
        const provider = state.provider;
        const url = state.url.trim();
        const key = `${provider}|${provider === 'openai' ? url : ''}`;
        if (!force && cache.has(key)) {
            modelRow.set_subtitle('Loading models…');
            cache.get(key).then(res => {
                if (seq === loadSeq)
                    applyModelOptions(res.models, res.note);
            });
            return;
        }
        modelRow.set_subtitle('Loading models…');
        const promise = fetchModelsForProvider(provider, url);
        cache.set(key, promise);
        promise.then(res => {
            if (seq === loadSeq)
                applyModelOptions(res.models, res.note);
        });
    };

    providerRow.connect('notify::selected', () => {
        state.provider = PROVIDERS[providerRow.selected] ?? '';
        state.model = '';
        syncVisibility();
        onChange({...state});
        loadModels(false);
    });
    modelRow.connect('notify::selected', () => {
        if (updatingModels)
            return;
        state.model = modelIds[modelRow.selected] ?? '';
        onChange({...state});
    });
    refreshBtn.connect('clicked', () => loadModels(true));
    effortRow.connect('notify::selected', () => {
        state.effort = EFFORTS[effortRow.selected] ?? '';
        onChange({...state});
    });
    urlRow.connect('changed', () => {
        state.url = urlRow.get_text();
        onChange({...state});
    });
    keyEnvRow.connect('changed', () => {
        state.key_env = keyEnvRow.get_text();
        onChange({...state});
    });

    add(providerRow);
    add(modelRow);
    add(effortRow);
    add(urlRow);
    add(keyEnvRow);

    loadModels(false);
    return () => ({...state});
}

export default class ComputerDivePreferences extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        window.set_title('Computer Dive Models');
        const data = readSettings();
        const modelCache = new Map();

        const save = () => {
            try {
                writeSettings(data);
            } catch (err) {
                logError(err, 'computer-dive prefs');
            }
        };

        const page = new Adw.PreferencesPage({
            title: 'Models',
            icon_name: 'preferences-system-symbolic',
        });

        const infoGroup = new Adw.PreferencesGroup({
            title: 'Provider Models',
            description: 'Updates ~/.config/computer-dive/settings.json. Restart Computer Dive to apply. Local STT, TTS, sound, and gate models are untouched.',
        });
        page.add(infoGroup);

        const brainGroup = new Adw.PreferencesGroup({
            title: 'Main Agent (Brain)',
            description: 'Default: claude-sonnet-5-6 (low effort). Web lookup always reuses this model at low effort.',
        });
        addRoleControls(brainGroup, false, data.brain ?? {}, modelCache, section => {
            const cleaned = cleanSection(section);
            if (cleaned)
                data.brain = cleaned;
            else
                delete data.brain;
            save();
        });
        page.add(brainGroup);

        const rolesGroup = new Adw.PreferencesGroup({
            title: 'Per-Job Overrides',
            description: 'Toggle off to keep Computer Dive’s default for that job.',
        });

        for (const role of ROLES) {
            const hasOverride = Boolean(data[role.key] && Object.keys(data[role.key]).length > 0);
            const expander = new Adw.ExpanderRow({
                title: role.title,
                subtitle: role.subtitle,
                show_enable_switch: true,
                enable_expansion: hasOverride,
                expanded: hasOverride,
            });
            const getState = addRoleControls(expander, true, data[role.key] ?? {}, modelCache, section => {
                if (!expander.enable_expansion)
                    return;
                const cleaned = cleanSection(section);
                if (cleaned)
                    data[role.key] = cleaned;
                else
                    delete data[role.key];
                save();
            });
            expander.connect('notify::enable-expansion', () => {
                if (expander.enable_expansion) {
                    const cleaned = cleanSection(getState());
                    if (cleaned)
                        data[role.key] = cleaned;
                    else
                        delete data[role.key];
                } else {
                    delete data[role.key];
                }
                save();
            });
            rolesGroup.add(expander);
        }

        page.add(rolesGroup);
        window.add(page);
    }
}
