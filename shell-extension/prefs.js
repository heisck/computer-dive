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

const CLAUDE_MODELS = [
    '',
    'claude-sonnet-5-6',
    'claude-opus-5-6',
    'claude-haiku-5-5',
    'claude-fable-5-2',
];
const CLAUDE_MODEL_LABELS = ['Default', ...CLAUDE_MODELS.slice(1)];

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
 * Populates provider, model, effort, and optional OpenAI-compatible fields into a container.
 * @param {any} container an Adw.PreferencesGroup or Adw.ExpanderRow
 * @param {boolean} isExpander
 * @param {Record<string, any>} initial
 * @param {(section: Record<string, string>) => void} onChange
 */
function addRoleControls(container, isExpander, initial, onChange) {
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
    const claudePresetRow = new Adw.ComboRow({
        title: 'Claude preset',
        model: Gtk.StringList.new(CLAUDE_MODEL_LABELS),
        selected: indexOf(CLAUDE_MODELS, state.model),
    });
    const modelRow = new Adw.EntryRow({
        title: 'Model name',
        text: state.model,
    });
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
        const isClaude = state.provider === '' || state.provider === 'claude';
        const isOpenai = state.provider === 'openai';
        claudePresetRow.visible = isClaude;
        urlRow.visible = isOpenai;
        keyEnvRow.visible = isOpenai;
    };
    syncVisibility();

    let syncingPreset = false;
    providerRow.connect('notify::selected', () => {
        state.provider = PROVIDERS[providerRow.selected] ?? '';
        syncVisibility();
        onChange({...state});
    });
    claudePresetRow.connect('notify::selected', () => {
        if (syncingPreset)
            return;
        const chosen = CLAUDE_MODELS[claudePresetRow.selected] ?? '';
        state.model = chosen;
        syncingPreset = true;
        modelRow.set_text(chosen);
        syncingPreset = false;
        onChange({...state});
    });
    modelRow.connect('changed', () => {
        state.model = modelRow.get_text();
        if (!syncingPreset) {
            syncingPreset = true;
            claudePresetRow.set_selected(indexOf(CLAUDE_MODELS, state.model.trim()));
            syncingPreset = false;
        }
        onChange({...state});
    });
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
    add(claudePresetRow);
    add(modelRow);
    add(effortRow);
    add(urlRow);
    add(keyEnvRow);

    return () => ({...state});
}

export default class ComputerDivePreferences extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        window.set_title('Computer Dive Models');
        const data = readSettings();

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
        addRoleControls(brainGroup, false, data.brain ?? {}, section => {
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
            const getState = addRoleControls(expander, true, data[role.key] ?? {}, section => {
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
