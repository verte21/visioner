local IS_WINDOWS = package.config:sub(1, 1) == "\\"
local SHELL_FLAVOR = "com.superlogical.terminal.shell"
local FLOAT_LABEL = "visioner-float"
local DOCK_LABEL = "visioner-dock"
local LEGACY_FLOAT_LABEL = "stage-float"
local LEGACY_DOCK_LABEL = "stage-dock"

local OVERLAY_LABELS = {
  [FLOAT_LABEL] = true,
  [DOCK_LABEL] = true,
  [LEGACY_FLOAT_LABEL] = true,
  [LEGACY_DOCK_LABEL] = true,
  ["mdpeek-float"] = true,
  ["mdpeek-dock"] = true,
  ["omnidiff-float"] = true,
  ["omnidiff-dock"] = true,
  ["hud-float"] = true,
  ["hud-dock"] = true,
  ["hud-tab"] = true,
  ["lazygit-float"] = true,
  ["scratch-float"] = true,
  ["btop-float"] = true,
}

local function file_exists(path)
  if not path or path == "" then
    return false
  end
  local f = io.open(path, "rb")
  if f then
    f:close()
    return true
  end
  return false
end

local function resolve_visioner_binary()
  local explicit = os.getenv("VISIONER_BIN") or os.getenv("REX_STAGE_BIN")
  if file_exists(explicit) then
    return explicit
  end

  local home = os.getenv("HOME") or os.getenv("USERPROFILE") or ""
  local candidates = {}

  if IS_WINDOWS then
    if home ~= "" then
      table.insert(candidates, home .. "\\.cargo\\bin\\visioner.exe")
      table.insert(candidates, home .. "\\.local\\bin\\visioner.exe")
      table.insert(candidates, home .. "\\.cargo\\bin\\rex-stage.exe")
    end
  else
    if home ~= "" then
      table.insert(candidates, home .. "/.local/bin/visioner")
      table.insert(candidates, home .. "/.cargo/bin/visioner")
      table.insert(candidates, home .. "/.local/bin/rex-stage")
    end
    table.insert(candidates, "/opt/homebrew/bin/visioner")
    table.insert(candidates, "/usr/local/bin/visioner")
  end

  for _, candidate in ipairs(candidates) do
    if file_exists(candidate) then
      return candidate
    end
  end

  return IS_WINDOWS and "visioner.exe" or "visioner"
end

local function resolve_active_window(view)
  if not view or not view.windows then
    return nil
  end
  for _, w in ipairs(view.windows) do
    if w.window_id == view.active_window_id then
      return w
    end
  end
  return view.windows[1]
end

local function resolve_block_cwd(block_id)
  if not block_id or block_id == "" then
    return nil
  end
  local proc = rex.block.call("com.superlogical.terminal", "process", {
    block_id = block_id,
  })
  if proc then
    if proc.foreground and proc.foreground.cwd and proc.foreground.cwd ~= "" then
      return proc.foreground.cwd
    end
    if proc.ancestors then
      for _, anc in ipairs(proc.ancestors) do
        if anc.cwd and anc.cwd ~= "" then
          return anc.cwd
        end
      end
    end
    if proc.home and proc.home ~= "" then
      return proc.home
    end
  end
  return nil
end

local function find_source_chat_block(win, preferred_block_id)
  if not win or not win.layers then
    return preferred_block_id
  end
  local fallback = nil
  for _, layer in ipairs(win.layers) do
    for _, blk in ipairs(layer.blocks or {}) do
      local lbl = blk.label or ""
      if not OVERLAY_LABELS[lbl] then
        if preferred_block_id and blk.block_id == preferred_block_id then
          return blk.block_id
        end
        if win.focused_block_id and blk.block_id == win.focused_block_id then
          fallback = blk.block_id
        elseif not fallback then
          fallback = blk.block_id
        end
      end
    end
  end
  return fallback or preferred_block_id
end

local function build_visioner_command(mode, session_id, src_block, explicit_path, purpose)
  local cmd = { resolve_visioner_binary(), "ui", "--mode", mode, "--follow-latest" }
  if session_id and session_id ~= "" then
    table.insert(cmd, "--session")
    table.insert(cmd, session_id)
  end
  if src_block and src_block ~= "" then
    table.insert(cmd, "--source-block")
    table.insert(cmd, src_block)
  end
  if explicit_path and explicit_path ~= "" then
    table.insert(cmd, "--path")
    table.insert(cmd, explicit_path)
  end
  if purpose and purpose ~= "" then
    table.insert(cmd, "--purpose")
    table.insert(cmd, purpose)
  end
  return cmd
end

local function is_float_label(label)
  return label == FLOAT_LABEL or label == LEGACY_FLOAT_LABEL
end

local function is_dock_label(label)
  return label == DOCK_LABEL or label == LEGACY_DOCK_LABEL
end

local function run_visioner_toggle(ctx, args)
  local view, err = rex.session.view{}
  if not view then
    error(err or "failed to inspect Rex session", 0)
  end
  local win = resolve_active_window(view)
  if not win then
    error("no active window in current session", 0)
  end

  local explicit_path = args and args.path and args.path ~= "" and args.path or nil
  local purpose = args and args.purpose and args.purpose ~= "" and args.purpose or nil

  for _, layer in ipairs(win.layers or {}) do
    if layer.kind ~= "tiled" then
      for _, blk in ipairs(layer.blocks or {}) do
        if is_float_label(blk.label) then
          local _, close_err = rex.session.close_layer{
            layer_id = layer.layer_id,
          }
          if close_err ~= nil then
            error(close_err, 0)
          end
          if not explicit_path then
            return { closed = true, layer_id = layer.layer_id }
          end
        end
      end
    else
      for _, blk in ipairs(layer.blocks or {}) do
        if is_dock_label(blk.label) then
          pcall(function()
            rex.call("block.close", {
              session_id = view.session_id,
              block_id = blk.block_id,
            })
          end)
        end
      end
    end
  end

  local src_block = find_source_chat_block(win, ctx.block_id)
  local cwd = (args and args.cwd and args.cwd ~= "" and args.cwd) or resolve_block_cwd(src_block)
  local cmd = build_visioner_command("float", view.session_id, src_block, explicit_path, purpose)

  local opts = {
    shell = "none",
    command = cmd,
  }
  if cwd and cwd ~= "" then
    opts.cwd = cwd
  end

  local created, create_err = rex.session.new_layer{
    window_id = win.window_id,
    bounds = { 0.04, 0.05, 0.92, 0.90 },
    focus = true,
    layout = {
      block = {
        flavor = SHELL_FLAVOR,
        label = FLOAT_LABEL,
        options = opts,
      },
    },
  }
  if create_err ~= nil then
    error(create_err, 0)
  end
  local new_block_id = created.block_ids and created.block_ids[1] or nil
  if new_block_id then
    rex.session.set_block_label{
      block_id = new_block_id,
      label = FLOAT_LABEL,
    }
  end
  return {
    opened = true,
    mode = "float",
    layer_id = created.layer_id,
    block_id = new_block_id,
    path = explicit_path,
  }
end

local function run_visioner_dock(ctx, args)
  local view, err = rex.session.view{}
  if not view then
    error(err or "failed to inspect Rex session", 0)
  end
  local win = resolve_active_window(view)
  if not win then
    error("no active window in current session", 0)
  end

  local explicit_path = args and args.path and args.path ~= "" and args.path or nil
  local purpose = args and args.purpose and args.purpose ~= "" and args.purpose or nil

  for _, layer in ipairs(win.layers or {}) do
    if layer.kind == "tiled" then
      for _, blk in ipairs(layer.blocks or {}) do
        if is_dock_label(blk.label) then
          local _, close_err = rex.call("block.close", {
            session_id = view.session_id,
            block_id = blk.block_id,
          })
          if close_err ~= nil then
            error(close_err, 0)
          end
          if not explicit_path then
            return { closed = true, block_id = blk.block_id }
          end
        end
      end
    else
      for _, blk in ipairs(layer.blocks or {}) do
        if is_float_label(blk.label) then
          pcall(function()
            rex.session.close_layer{
              layer_id = layer.layer_id,
            }
          end)
        end
      end
    end
  end

  local src_block = find_source_chat_block(win, ctx.block_id)
  local cwd = (args and args.cwd and args.cwd ~= "" and args.cwd) or resolve_block_cwd(src_block)
  local cmd = build_visioner_command("dock", view.session_id, src_block, explicit_path, purpose)

  local opts = {
    shell = "none",
    command = cmd,
  }
  if cwd and cwd ~= "" then
    opts.cwd = cwd
  end

  local anchor_id = src_block
  for _, layer in ipairs(win.layers or {}) do
    if layer.kind == "tiled" then
      if layer.layout and layer.layout.split and layer.layout.split.split_id then
        anchor_id = layer.layout.split.split_id
      elseif not anchor_id and layer.blocks and layer.blocks[1] then
        anchor_id = layer.blocks[1].block_id
      end
      break
    end
  end

  local split_ratio = (args and args.ratio) or 0.56
  local created, split_err = rex.session.new_split{
    anchor_id = anchor_id,
    direction = "horizontal",
    side = "after",
    ratio = split_ratio,
    focus = true,
    layout = {
      block = {
        flavor = SHELL_FLAVOR,
        label = DOCK_LABEL,
        options = opts,
      },
    },
  }
  if split_err ~= nil then
    error(split_err, 0)
  end
  local new_block_id = created.block_ids and created.block_ids[1] or nil
  if new_block_id then
    rex.session.set_block_label{
      block_id = new_block_id,
      label = DOCK_LABEL,
    }
  end
  return {
    opened = true,
    mode = "dock",
    block_id = new_block_id,
    path = explicit_path,
  }
end

rex.action{
  name = "visioner_toggle",
  title = "Visioner: Toggle Floating Visual Architecture Overlay",
  description = "Open or close the Visioner GPU C4 Architecture, Deep Learning & Code-Spec overlay.",
  category = "View",
  keywords = "visioner vis stage c4 diagram animation flow learn build overlay float",
  args = {
    path = "string?",
    cwd = "string?",
    purpose = "string?",
  },
  run = run_visioner_toggle,
}

rex.action{
  name = "visioner_dock",
  title = "Visioner: Toggle Docked Live Companion Split",
  description = "Open or close a right-hand docked Visioner split following the latest agent diagram.",
  category = "View",
  keywords = "visioner vis stage c4 diagram animation flow learn build dock split companion",
  args = {
    path = "string?",
    cwd = "string?",
    ratio = "number?",
    purpose = "string?",
  },
  run = run_visioner_dock,
}

rex.action{
  name = "stage_toggle",
  title = "Visioner (Alias): Toggle Floating Overlay",
  description = "Backwards-compatible alias for visioner_toggle.",
  category = "View",
  keywords = "stage visioner float",
  args = {
    path = "string?",
    cwd = "string?",
    purpose = "string?",
  },
  run = run_visioner_toggle,
}

rex.action{
  name = "stage_dock",
  title = "Visioner (Alias): Toggle Docked Split",
  description = "Backwards-compatible alias for visioner_dock.",
  category = "View",
  keywords = "stage visioner dock",
  args = {
    path = "string?",
    cwd = "string?",
    ratio = "number?",
    purpose = "string?",
  },
  run = run_visioner_dock,
}

local function register_default_binding(chord, action_name)
  pcall(function()
    local existing = rex.bindings{ key = chord }
    if not existing or #existing == 0 then
      rex.bind(chord, action_name)
    end
  end)
end

if IS_WINDOWS then
  register_default_binding("ctrl+shift+d", "visioner_toggle")
  register_default_binding("ctrl+alt+d", "visioner_dock")
else
  register_default_binding("shift+cmd+e", "visioner_toggle")
  register_default_binding("alt+cmd+e", "visioner_dock")
end
