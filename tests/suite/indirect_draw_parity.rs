//! GPU-generated indirect draw command contracts.

use keystone as k;
#[cfg(feature = "gpu")]
use k::hiz_culling::{CullSettings, HiZBuffer, HiZObject};
use k::indirect_draw::{DrawArgs, IndirectPlan, IndirectSettings};

fn settings() -> IndirectSettings { IndirectSettings::new(6, 64).unwrap() }

#[test]
fn settings_and_commands_serialize() {
    let s = settings();
    assert_eq!(IndirectSettings::from_json(&s.to_json()).unwrap(), s);
    assert!(IndirectSettings::new(0, 64).is_err());
    let args = DrawArgs { vertex_count: 6, instance_count: 2, first_vertex: 0, first_instance: 0 };
    assert_eq!(DrawArgs::from_json(&args.to_json()).unwrap(), args);
    assert_eq!(args.report()["instance_count"], 2);
}

#[test]
fn compaction_is_deterministic_and_bounded() {
    let visibility = [false, true, false, true];
    let plan = IndirectPlan::build(&settings(), &visibility).unwrap();
    assert_eq!(plan.args.instance_count, 2);
    assert_eq!(plan.draw_list, vec![1, 3]);
    assert_eq!(plan, IndirectPlan::build(&settings(), &visibility).unwrap());
    assert_eq!(plan.report()["instances"], 2);
    let too_many: Vec<bool> = (0..65).map(|_| true).collect();
    assert!(IndirectPlan::build(&settings(), &too_many).is_err());
}

#[cfg(feature = "gpu")]
#[test]
fn hardware_indirect_args_drive_visible_pixels() {
    let Some(device) = k::gpu_device::WgpuDevice::new() else { return; };
    let cull = CullSettings::new(64, 48, 0.01).unwrap();
    let objects = vec![
        HiZObject::new(1, [20.0, 20.0, 8.0, 8.0], 0.8).unwrap(),
        HiZObject::new(2, [45.0, 20.0, 8.0, 8.0], 0.8).unwrap(),
    ];
    let mut depths = vec![1.0f32; 64 * 48];
    for y in 16..32 { for x in 16..32 { depths[y * 64 + x] = 0.1; } }
    let hiz = HiZBuffer::new(64, 48, &depths).unwrap();
    let (_, visibility) = device.render_hiz_culled(&cull, &objects, &hiz, 64, 48).unwrap();
    assert_eq!(visibility, vec![false, true]);
    let (pixels, args, draw_list) =
        device.render_indirect_culled(&settings(), &objects, &visibility, 64, 48).unwrap();
    assert_eq!(args.instance_count, 1);
    assert_eq!(draw_list, vec![1]);
    assert_eq!(pixels.len(), 64 * 48 * 3);
    assert_eq!((pixels.clone(), args.clone(), draw_list.clone()),
        device.render_indirect_culled(&settings(), &objects, &visibility, 64, 48).unwrap());
    assert!(pixels.iter().any(|value| *value > 0));
    let all = [true, true];
    let (both, args_both, _) =
        device.render_indirect_culled(&settings(), &objects, &all, 64, 48).unwrap();
    assert_eq!(args_both.instance_count, 2);
    assert_ne!(pixels, both, "more visible instances must change pixels");
}

