-- Run from the repo root with the bundled mpv, --vo=null --no-audio.
-- Feed recorded mpv property deltas to the actual production script.
local real = require 'mp'
local function simulate(mode)
    local props = {['time-pos']=0, ['frame-drop-count']=0, ['container-fps']=30}
    local now, monitor, report, removed = 0, nil, nil, 0
    local function noop() end
    local observers, events = {}, {}
    local mp = {
        create_osd_overlay=function() return {} end,
        get_time=function() return now end,
        get_property_number=function(k,def) return props[k] or def end,
        get_property_bool=function(k) return props[k] end,
        enable_messages=noop, register_script_message=noop,
        observe_property=function(k,_,fn) observers[k]=observers[k] or fn end,
        register_event=function(k,fn) events[k]=events[k] or fn end,
        add_periodic_timer=function(interval,fn)
            assert(interval==1)
            monitor=fn
            return {kill=function() monitor=nil end}
        end,
        get_property_native=function(k) assert(k=='vf');return {{name='fruc_vulkan'}} end,
        set_property_native=function(k,v)
            assert(k=='vf' and #v==0)
            removed=removed+1
            return true
        end,
        commandv=function(cmd,name,value)
            assert(cmd=='script-message' and name=='bilidesk-enhancement')
            report=value
        end,
    }
    local old, options = package.loaded.mp, package.loaded['mp.options']
    package.loaded.mp = mp
    package.loaded['mp.options'] = {read_options=function(opts)
        opts.enhance, opts.sourcefps = mode, 30
    end}
    dofile('native/wallpaper.lua')
    package.loaded.mp, package.loaded['mp.options'] = old, options
    if mode=='off' or mode=='vsr' then assert(not monitor); return end
    local function tick(delta,lost)
        now=now+1
        props['time-pos']=props['time-pos']+delta
        props['frame-drop-count']=props['frame-drop-count']+lost
        monitor()
    end
    tick(1,100)
    for _=1,6 do tick(1,1) end
    tick(.45,20)
    tick(1,0)
    for _,key in ipairs({'pause','paused-for-cache','seeking','core-idle'}) do
        tick(.45,20)
        props[key]=true
        tick(0,20)
        props[key]=false
        tick(.45,20)
        assert(not report)
    end
    tick(1,0)
    tick(.5,20)
    events.seek()
    tick(10,20)
    assert(not report)
    tick(.45,20)
    tick(.45,20)
    assert(not monitor)
    assert(report==(mode=='flow' and 'flow-bypassed' or 'unavailable'))
    assert(removed==(mode=='flow' and 1 or 0))
    events['playback-restart']()
end
for _,mode in ipairs({'flow','both','vsr','off'}) do simulate(mode) end
print('CADENCE_TESTS_PASSED')
real.commandv('quit',0)
