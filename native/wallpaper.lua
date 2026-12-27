-- One decoded frame for all columns. The GPU repeats it before scaling.
local mp = require 'mp'
local opts = {columns=0, progress=false, width=1920, height=1080, enhance='off',
    sourcefps=0, duration=0, offset=0}
require 'mp.options'.read_options(opts, 'wallpaper')
local combined = opts.enhance == 'both'
local useVsr = combined or opts.enhance == 'vsr'
local bar = mp.create_osd_overlay('ass-events')
local shader = 'tile.glsl'
local timer, previous, layout
local function draw()
    if not opts.progress then
        if previous then bar:remove(); previous=nil end
        return
    end
    local ratio
    if combined then
        local pos = mp.get_property_number('time-pos')
        ratio = pos and opts.duration > 0 and (pos+opts.offset)*100/opts.duration or nil
    else
        ratio = mp.get_property_number('percent-pos')
    end
    if not ratio then bar:remove(); previous = nil; return end
    local w, h = mp.get_osd_size()
    if w < 1 or h < 1 then return end
    local x = math.floor(w * math.min(100, math.max(0, ratio)) / 100 + .5)
    if previous == x and bar.res_x == w and bar.res_y == h then return end
    previous = x
    bar.res_x, bar.res_y = w, h
    bar.data = string.format('{\\an7\\pos(0,0)\\bord0\\shad0\\1c&H9972FB&\\p1}m 0 0 l %d 0 %d 2 0 2', x, x)
    bar:update()
end
local function refresh()
    if timer then timer:kill(); timer=nil end
    draw()
    if opts.progress and not mp.get_property_bool('pause') and not mp.get_property_bool('paused-for-cache') then
        -- The bar moves in whole pixels. Sample twice per pixel on long videos.
        local duration = combined and opts.duration or mp.get_property_number('duration',0)
        local interval = math.max(1/60, math.min(.125, duration/(2*math.max(1,opts.width))))
        timer = mp.add_periodic_timer(interval, draw)
    end
end
local function tile()
    local w,h = mp.get_property_number('width'),mp.get_property_number('height')
    if not w or not h or w<1 or h<1 then return end
    local n = 1
    local aspect = opts.width / opts.height
    if w < h and opts.columns ~= -1 then
        n = opts.columns >= 2 and opts.columns or math.max(1,math.min(12,math.floor(aspect*h/w+.5)))
    end
    if layout == n then return end
    layout = n
    if n>1 then
        local scale = aspect*h/(n*w)
        mp.set_property('glsl-shader-opts', string.format('bdcols=%d,bdx=%f,bdy=%f',n,math.min(scale,1),math.min(1/scale,1)))
        mp.set_property_native('glsl-shaders',{shader})
        mp.set_property_number('video-aspect-override',aspect)
    else
        mp.set_property_native('glsl-shaders',{})
        mp.set_property_number('video-aspect-override',-1)
    end
end

-- Use the decoded dimensions, never the enlarged filter output. One portrait
-- column is the scaling target; the shader subsequently repeats that column.
local vsrScale, vsrEnabled, lastReport, checks
local function report(value)
    if lastReport == value then return end
    lastReport = value
    mp.commandv('script-message', 'bilidesk-enhancement', value)
end
-- A negotiated 2x rate does not imply the GPU can present frames in real time.
-- Use deltas so previous stalls and startup drops do not poison later samples.
local monitor, sample, strikes, bypassed
local function resetSamples()
    sample, strikes = nil, 0
end
local function checkCadence()
    if mp.get_property_bool('pause') or mp.get_property_bool('paused-for-cache')
        or mp.get_property_bool('seeking') or mp.get_property_bool('core-idle') then
        resetSamples()
        return
    end
    local pos = mp.get_property_number('time-pos')
    local drops = mp.get_property_number('frame-drop-count')
    local fps = opts.sourcefps
    if fps <= 0 then fps = mp.get_property_number('container-fps', 0) end
    if not pos or not drops or fps <= 0 then resetSamples(); return end
    local old = sample
    sample = {time=mp.get_time(), pos=pos, drops=drops}
    if not old then return end
    local dt, advance, lost = sample.time-old.time, pos-old.pos, drops-old.drops
    if dt < .6 or dt > 2.5 or advance < 0 or advance > dt*1.3 or lost < 0 then
        resetSamples()
        return
    end
    local expected = 2*fps*dt
    if lost >= expected*.2 or (lost >= 3 and advance < dt*.8) then
        strikes = strikes+1
    else
        strikes = 0
    end
    if strikes < 2 then return end
    bypassed = true
    monitor:kill()
    if checks then checks:kill() end
    -- Standalone interpolation lives in mpv. Remove only our filter without
    -- seeking, disturbing the tile shader, or renegotiating the source URL.
    if not combined then
        local filters = mp.get_property_native('vf', {})
        if #filters == 1 and filters[1].name == 'fruc_vulkan'
            and mp.set_property_native('vf', {}) then
            report('flow-bypassed')
            return
        end
    end
    -- Combined mode interpolates upstream in FFmpeg. Use the host's existing
    -- per-video fallback, which restarts at the last saved playback position.
    report('unavailable')
end
if combined or opts.enhance == 'flow' then
    resetSamples()
    monitor = mp.add_periodic_timer(1, checkCadence)
    mp.observe_property('pause','bool',resetSamples)
    mp.observe_property('paused-for-cache','bool',resetSamples)
    mp.register_event('seek',resetSamples)
end
if useVsr then
    mp.enable_messages('v')
    mp.register_event('log-message', function(e)
        if e.prefix == 'd3d11vpp' and e.text:find('NVIDIA RTX Super Resolution enabled', 1, true) then
            vsrEnabled = true
            mp.enable_messages('no')
        end
    end)
end
local function scaleVideo()
    if not useVsr then return end
    local w,h = mp.get_property_number('video-params/w'),mp.get_property_number('video-params/h')
    if not w or not h or w<1 or h<1 or not layout then return end
    local x,y = opts.width / layout / w, opts.height / h
    local fill = layout > 1 or mp.get_property_number('panscan',0) > 0
    local scale = math.min(4, 3840/math.max(w,h), 2160/math.min(w,h),
        fill and math.max(x,y) or math.min(x,y))
    scale = math.max(1,scale)
    if vsrScale == scale then return end
    local old = vsrScale
    vsrScale = scale
    if old and old > 1 then mp.commandv('vf','remove','@bdvsr') end
    if scale <= 1 then report('native'); return end
    mp.commandv('vf','add',string.format('@bdvsr:d3d11vpp=scale=%.6f:scaling-mode=nvidia',scale))
end
local function measure()
    if opts.enhance == 'off' then return end
    local output = mp.get_property_number('video-out-params/w')
    local height = mp.get_property_number('video-out-params/h')
    local w = mp.get_property_number('video-params/w')
    if not output or not height or not w then return end
    if useVsr then
        if vsrScale == 1 then return end
        if vsrEnabled and output > w then
            if combined then
                local out = mp.get_property_number('estimated-vf-fps')
                if not out or opts.sourcefps<=0 or math.abs(out/opts.sourcefps-2)>.05 then return end
                report(string.format('both:%dx%d:%.1f:%.1f',output,height,opts.sourcefps,out))
            else
                report(string.format('vsr:%dx%d',output,height))
            end
            return true
        end
    else
        local fps = mp.get_property_number('container-fps')
        local out = mp.get_property_number('estimated-vf-fps')
        if fps and fps>0 and out and math.abs(out/fps-2)<0.015 then
            report(string.format('flow:%.1f:%.1f',fps,out))
            return true
        end
    end
end
local function verify()
    if opts.enhance == 'off' or bypassed then return end
    resetSamples()
    if checks then checks:kill() end
    local attempts=0
    checks=mp.add_periodic_timer(.25,function()
        if mp.get_property_bool('pause') or mp.get_property_bool('paused-for-cache') then return end
        attempts=attempts+1
        if measure() or vsrScale==1 or attempts>=12 then
            checks:kill()
            if useVsr then mp.enable_messages('no') end
            if attempts>=12 and not lastReport then report('unavailable') end
        end
    end)
end
mp.register_event('file-loaded',function() tile();refresh();mp.commandv('script-message','bilidesk-ready') end)
mp.register_event('video-reconfig',function() tile();scaleVideo();draw() end)
mp.register_event('playback-restart',verify)
mp.register_script_message('bilidesk-settings',function(cols,progress)
    opts.columns=tonumber(cols);opts.progress=progress=='yes';tile();scaleVideo();refresh()
end)
mp.observe_property('pause','bool',refresh)
mp.observe_property('paused-for-cache','bool',refresh)
mp.register_event('seek',draw)
