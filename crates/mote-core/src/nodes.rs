//! Every built-in node type. This file is the engine's feature list and its public contract:
//! `mote api`, the C# classes and the scene checker are generated from it.
//!
//! Units: 2D uses pixels with y down; 3D uses metres with y up and -z forward; angles are
//! radians unless the name ends in `_degrees`; time is seconds.

use crate::node_types;
use crate::registry::Hint::*;
use crate::value::{rgba, Value};
use glam::{Quat, Vec2, Vec3};

const WHITE: Value = rgba(1.0, 1.0, 1.0, 1.0);
const IMG: &[&str] = &["png", "jpg", "jpeg", "webp", "svg"];
const SOUND: &[&str] = &["ogg", "wav", "mp3", "flac"];
const MODEL: &[&str] = &["glb", "gltf"];

fn list() -> Vec<Value> {
    Vec::new()
}
fn map() -> std::collections::BTreeMap<String, Value> {
    Default::default()
}
fn v2(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

node_types! {
"Base of every node. On its own it groups children or holds a script."
Node {
    props {
        "Name of the C# class that drives this node." script: Str = "";
        "Group names. Query with `find group=enemies` or `GetTree().GetNodesInGroup`." groups: List = list();
        "When callbacks, timers and animation run. `inherit` follows the parent; the root counts as `pausable`." process_mode: Str = "inherit", Enum(&["inherit", "pausable", "when_paused", "always", "disabled"]);
        "Order of script callbacks; lower runs first, ties follow tree order." process_priority: Int = 0;
        "Why this node exists. For whoever reads the scene next." doc: Str = "";
        "Free-form data attached to the node." meta: Map = map();
    }
    signals {
        "The node and its children are in the tree and initialised." ready("");
        "The node is about to leave the tree." tree_exiting("");
    }
    methods {
        "Delete the node and its children at the end of this tick." queue_free "()";
        "Put a node that has no parent under this one, and start it." add_child "(child: Node)";
        "Take a child out of the tree without freeing it." remove_child "(child: Node)";
        "Set a property, usable as a signal target." set "(property: Str, value: Any)";
        "Add the node to a group." add_to_group "(group: Str)";
        "Remove the node from a group." remove_from_group "(group: Str)";
        "Animate a property. Easing is `linear` or `in|out|inout_` + `sine|quad|cubic|back|elastic|bounce|expo`. Emits `finished_signal` on this node when given." tween "(property: Str, to: Any, duration: Float, easing: Str = \"linear\", delay: Float = 0, finished_signal: Str = \"\")";
        "Stop tweens on this node, or only those on one property." stop_tweens "(property: Str = \"\")";
    }
}

"Counts down and emits `timeout`."
Timer: Node {
    props {
        "Seconds until `timeout`." wait_time: Float = 1.0, Range(0.0, 1e9);
        "Stop after one timeout instead of repeating." one_shot: Bool = false;
        "Start when the scene starts." autostart: Bool = false;
        "Do not count." paused: Bool = false;
        "Seconds left; 0 when stopped." time_left: Float = 0.0, State;
        "Counting now." running: Bool = false, State;
    }
    signals { "The wait time elapsed." timeout(""); }
    methods {
        "Start or restart. A positive time replaces `wait_time`." start "(time: Float = -1)";
        "Stop without emitting." stop "()";
    }
}

"Plays keyframed property animations on other nodes."
AnimationPlayer: Node {
    props {
        "Animations by name, inline or in `.anim` files. See the `animation` resource." animations: Map = map(), Resource("animation_library");
        "Node that track paths start from." root_node: Path = "..";
        "Animation to play when the scene starts." autoplay: Str = "";
        "Playback speed; negative plays backwards." speed_scale: Float = 1.0;
        "Default cross-fade in seconds." blend_time: Float = 0.0, Range(0.0, 60.0);
        "Animation being played." current_animation: Str = "", State;
        "Position in seconds." current_position: Float = 0.0, State;
        "Playing now." playing: Bool = false, State;
        "Animations waiting to play." queue_list: List = list(), State;
        "Cross-fade source values and progress." blend_state: Map = map(), State;
    }
    signals {
        "A non-looping animation reached its end." animation_finished("name: Str");
        "An animation started." animation_started("name: Str");
    }
    methods {
        "Play an animation, cross-fading from the current pose." play "(name: Str, blend: Float = -1, speed: Float = 1, from_end: Bool = false)";
        "Play after the current animation ends." queue "(name: Str)";
        "Stop. Keeps the pose." stop "()";
        "Jump to a time and apply it." seek "(time: Float)";
    }
}

"Plays a sound without position: music, UI, narration."
AudioStreamPlayer: Node {
    props {
        "Sound file." stream: Asset = "", File(SOUND);
        "Synthesised sound used when `stream` is empty. See the `synth` resource." synth: Map = map(), Resource("synth");
        "Song written as notes, used when `stream` and `synth` are empty. See the `music` resource." music: Map = map(), Resource("music");
        "Gain in decibels." volume_db: Float = 0.0, Range(-80.0, 24.0);
        "Speed and pitch factor." pitch_scale: Float = 1.0, Range(0.01, 16.0);
        "Repeat when finished." looping: Bool = false;
        "Play when the scene starts." autoplay: Bool = false;
        "Mixer bus." bus: Str = "Master";
        "Sounds that may overlap from this player." max_polyphony: Int = 1, Range(1.0, 64.0);
        "Hold the sound where it is." stream_paused: Bool = false;
        "Playing now. True until every overlapping sound has ended." playing: Bool = false, State;
        "Seconds into the newest sound." playback_position: Float = 0.0, State;
    }
    signals { "The sound ended by itself, and no other sound of this player is left." finished(""); }
    methods {
        "Start playing." play "(from: Float = 0)";
        "Stop, with an optional fade in seconds." stop "(fade: Float = 0)";
        "Jump to a time in seconds; plays from there if stopped." seek "(position: Float)";
    }
}

// ---------------------------------------------------------------- 2D

"Base of everything placed in 2D."
Node2D: Node {
    props {
        "Offset from the parent in pixels." position: Vec2 = Vec2::ZERO;
        "Rotation, clockwise on screen." rotation: Float = 0.0;
        "Same rotation in degrees." rotation_degrees: Float = 0.0, Virtual;
        "Scale." scale: Vec2 = Vec2::ONE;
        "Position in the world, ignoring the parent." global_position: Vec2 = Vec2::ZERO, Virtual;
        "Rotation in the world." global_rotation: Float = 0.0, Virtual;
        "Draw this node and its children." visible: Bool = true;
        "Tint of this node and its children." modulate: Color = WHITE;
        "Tint of this node only." self_modulate: Color = WHITE;
        "Draw order; higher is in front. Relative to the parent." z_index: Int = 0, Range(-4096.0, 4096.0);
        "Draw children sorted by their y position." y_sort_enabled: Bool = false;
        "Blend mode." blend_mode: Str = "mix", Enum(&["mix", "add", "multiply", "premultiplied"]);
        "WGSL material for this node. See the `shader2d` resource." shader: Map = map(), Resource("shader2d");
        "Drawn on top of lights, at full brightness." unshaded: Bool = false;
    }
    methods {
        "Turn so that +x points at a world position." look_at "(point: Vec2)";
        "World position to local." to_local "(point: Vec2) -> Vec2";
        "Local position to world." to_global "(point: Vec2) -> Vec2";
        "Show the node." show "()";
        "Hide the node." hide "()";
    }
}

"A named 2D point: spawn positions, attachment points."
Marker2D: Node2D {}

"Draws its children in a separate layer that ignores the 2D camera."
CanvasLayer: Node {
    props {
        "Layer order; the world is layer 0." layer: Int = 1;
        "Shift of the layer." offset: Vec2 = Vec2::ZERO;
        "Scale of the layer." scale: Vec2 = Vec2::ONE;
        "Draw the layer." visible: Bool = true;
        "Move with the camera instead of staying on screen." follow_viewport: Bool = false;
    }
}

"Shows an image."
Sprite2D: Node2D {
    props {
        "Image file." texture: Asset = "", File(IMG);
        "Center on the position instead of using it as top left." centered: Bool = true;
        "Offset of the image." offset: Vec2 = Vec2::ZERO;
        "Mirror horizontally." flip_h: Bool = false;
        "Mirror vertically." flip_v: Bool = false;
        "Columns of the sprite sheet." hframes: Int = 1, Range(1.0, 4096.0);
        "Rows of the sprite sheet." vframes: Int = 1, Range(1.0, 4096.0);
        "Cell of the sprite sheet, counted from the top left." frame: Int = 0;
        "Part of the image as [x, y, width, height] in pixels; all zero uses the whole image." region: Vec4 = glam::Vec4::ZERO;
        "Sampling. `inherit` uses the project setting." texture_filter: Str = "inherit", Enum(&["inherit", "nearest", "linear"]);
        "Size to draw at in pixels; zero uses the image size." size: Vec2 = Vec2::ZERO;
    }
}

"Plays frame animations."
AnimatedSprite2D: Node2D {
    props {
        "Animations, inline or a `.frames` file. See the `sprite_frames` resource." sprite_frames: Map = map(), Resource("sprite_frames");
        "Animation shown." animation: Str = "default";
        "Frame shown." frame: Int = 0;
        "Speed factor." speed_scale: Float = 1.0;
        "Animation to play when the scene starts." autoplay: Str = "";
        "Center on the position." centered: Bool = true;
        "Offset of the image." offset: Vec2 = Vec2::ZERO;
        "Mirror horizontally." flip_h: Bool = false;
        "Mirror vertically." flip_v: Bool = false;
        "Sampling." texture_filter: Str = "inherit", Enum(&["inherit", "nearest", "linear"]);
        "Playing now." playing: Bool = false, State;
        "Progress of the frame, 0..1." frame_progress: Float = 0.0, State;
    }
    signals {
        "A non-looping animation ended." animation_finished("");
        "The shown frame changed." frame_changed("");
    }
    methods {
        "Play an animation; empty resumes the current one." play "(name: Str = \"\", speed: Float = 1)";
        "Stop and go to the first frame." stop "()";
        "Stop at the current frame." pause "()";
    }
}

"Draws a primitive shape without needing art."
DrawShape2D: Node2D {
    props {
        "Shape." shape: Str = "rect", Enum(&["rect", "circle", "capsule", "triangle", "star", "ring"]);
        "Width and height in pixels." size: Vec2 = v2(32.0, 32.0);
        "Fill." color: Color = WHITE;
        "Second color of a top to bottom gradient; transparent black means none." color2: Color = rgba(0.0, 0.0, 0.0, 0.0);
        "Outline." outline_color: Color = rgba(0.0, 0.0, 0.0, 1.0);
        "Outline width in pixels." outline_width: Float = 0.0, Range(0.0, 1000.0);
        "Corner radius of a rect." corner_radius: Float = 0.0, Range(0.0, 10000.0);
        "Points of a star, or percentage hole of a ring (0..100)." param: Float = 5.0;
    }
}

"Draws a filled polygon."
Polygon2D: Node2D {
    props {
        "Corners as [[x, y], ...]." polygon: List = list();
        "Fill." color: Color = WHITE;
        "Repeating image." texture: Asset = "", File(IMG);
        "Scale of the image." texture_scale: Vec2 = Vec2::ONE;
    }
}

"Draws a line through points."
Line2D: Node2D {
    props {
        "Points as [[x, y], ...]." points: List = list();
        "Width in pixels." width: Float = 4.0, Range(0.0, 10000.0);
        "Color." default_color: Color = WHITE;
        "Color at the end; transparent black means the same color." end_color: Color = rgba(0.0, 0.0, 0.0, 0.0);
        "Join the last point to the first." closed: Bool = false;
        "Corners." joint_mode: Str = "round", Enum(&["sharp", "round"]);
        "Ends." cap_mode: Str = "round", Enum(&["none", "round"]);
    }
    methods {
        "Append a point." add_point "(point: Vec2)";
        "Remove all points." clear_points "()";
    }
}

"Text placed in the 2D world. For menus and HUDs use `UILayer`."
Label2D: Node2D {
    props {
        "Text." text: Str = "";
        "Font file; empty uses the built-in font." font: Asset = "", File(&["ttf", "otf", "ttc"]);
        "Font size in pixels." font_size: Float = 16.0, Range(1.0, 1000.0);
        "Text color." color: Color = WHITE;
        "Outline color." outline_color: Color = rgba(0.0, 0.0, 0.0, 1.0);
        "Outline width in pixels." outline_size: Float = 0.0, Range(0.0, 64.0);
        "Alignment around the position." align: Str = "center", Enum(&["left", "center", "right"]);
        "Wrap width in pixels; 0 does not wrap." wrap_width: Float = 0.0;
    }
}

"A grid of tiles, with collision taken from the tile set."
TileMapLayer: Node2D {
    props {
        "Tiles, inline or a `.tileset` file. See the `tile_set` resource." tile_set: Map = map(), Resource("tile_set");
        "Rows of text; each character is a tile, looked up in the tile set `legend`. Space and `.` are empty." rows: List = list();
        "Cell of the top left character of `rows`." origin: Vec2 = Vec2::ZERO;
        "Cells set at run time as {\"x,y\": tile}." cells: Map = map(), State;
        "Give solid tiles collision." collision_enabled: Bool = true;
        "Let solid tiles block light. See `occluder` in the tile set." occlusion_enabled: Bool = true;
    }
    methods {
        "Tile name at a cell, or an empty string." get_cell "(x: Int, y: Int) -> Str";
        "Set a cell; an empty name erases it." set_cell "(x: Int, y: Int, tile: Str)";
        "Cell that contains a world position." world_to_cell "(point: Vec2) -> Vec2";
        "World position of the center of a cell." cell_to_world "(cell: Vec2) -> Vec2";
        "All cells holding a tile." get_used_cells "(tile: Str = \"\") -> List";
    }
}

"Decides which part of the 2D world is visible."
Camera2D: Node2D {
    props {
        "Use this camera. The last enabled one in the tree wins." enabled: Bool = true;
        "Magnification." zoom: Vec2 = Vec2::ONE;
        "Shift from the position." offset: Vec2 = Vec2::ZERO;
        "Follow smoothly." position_smoothing_enabled: Bool = false;
        "Follow speed." position_smoothing_speed: Float = 5.0, Range(0.0, 1000.0);
        "World limits as [left, top, right, bottom]; all zero means none." limits: Vec4 = glam::Vec4::ZERO;
        "Free movement of the target before the camera follows, as [half width, half height]." drag_margin: Vec2 = Vec2::ZERO;
        "Turn with the node." rotating: Bool = false;
        "Position after smoothing and limits." screen_center: Vec2 = Vec2::ZERO, State;
        "Remaining shake strength in pixels." shake_strength: Float = 0.0, State;
        "How fast the shake fades, per second." shake_decay: Float = 5.0;
        "Current shake offset." shake_offset: Vec2 = Vec2::ZERO, State;
        "The camera has been placed once, so smoothing may start." initialized: Bool = false, State;
    }
    methods {
        "Shake the view." shake "(strength: Float, decay: Float = 5)";
        "Jump to the target without smoothing." reset_smoothing "()";
    }
}

"Scrolls its children at a different speed than the camera."
Parallax2D: Node2D {
    props {
        "Scroll factor; 0 is fixed to the screen, 1 is the world." scroll_scale: Vec2 = Vec2::ONE;
        "Own movement in pixels per second." autoscroll: Vec2 = Vec2::ZERO;
        "Repeat distance in pixels; 0 does not repeat." repeat_size: Vec2 = Vec2::ZERO;
        "Accumulated movement." scroll_offset: Vec2 = Vec2::ZERO, State;
    }
}

"Emits simple 2D particles."
Particles2D: Node2D {
    props {
        "Emit now." emitting: Bool = true;
        "Particles alive at full rate." amount: Int = 16, Range(1.0, 100000.0);
        "Seconds a particle lives." lifetime: Float = 1.0, Range(0.01, 600.0);
        "Random part of the lifetime, 0..1." lifetime_randomness: Float = 0.0, Range(0.0, 1.0);
        "Emit once, then stop." one_shot: Bool = false;
        "0 emits evenly, 1 emits everything at once." explosiveness: Float = 0.0, Range(0.0, 1.0);
        "Image; empty draws soft dots." texture: Asset = "", File(IMG);
        "Emission area." emission_shape: Str = "point", Enum(&["point", "circle", "rect"]);
        "Half size of the area." emission_extents: Vec2 = v2(16.0, 16.0);
        "Main direction." direction: Vec2 = v2(0.0, -1.0);
        "Spread around the direction in degrees." spread: Float = 45.0, Range(0.0, 180.0);
        "Slowest and fastest start speed." initial_velocity: Vec2 = v2(50.0, 100.0);
        "Acceleration." gravity: Vec2 = v2(0.0, 98.0);
        "Slow down per second." damping: Float = 0.0;
        "Slowest and fastest spin in degrees per second." angular_velocity: Vec2 = Vec2::ZERO;
        "Smallest and largest size in pixels." particle_size: Vec2 = v2(4.0, 8.0);
        "Size factor at the end of life." scale_end: Float = 1.0;
        "Colors over life, evenly spaced." colors: List = vec![Value::from("#ffffff"), Value::from("#ffffff00")];
        "Particles stay in the world when the node moves." world_space: Bool = true;
        "Counts up at each restart." restart_count: Int = 0, State;
        "Game time of the last restart in seconds." start_time: Float = 0.0, State;
    }
    signals { "A one shot emission ended." finished(""); }
    methods { "Emit from the start." restart "()"; }
}

"Base of 2D lights. Lights only show when the scene has a `CanvasModulate`."
Light2D: Node2D {
    props {
        "Light on." enabled: Bool = true;
        "Color." color: Color = WHITE;
        "Strength." energy: Float = 1.0, Range(0.0, 100.0);
        "Stop at `LightOccluder2D` nodes and at the solid tiles of a `TileMapLayer`." shadow_enabled: Bool = false;
        "Light left inside shadows; alpha is its strength." shadow_color: Color = rgba(0.0, 0.0, 0.0, 0.0);
        "Softness of shadow edges: size of the light in pixels. Edges get wider with the distance from what casts them. 0 is sharp." shadow_filter_smooth: Float = 12.0, Range(0.0, 1000.0);
        "Bit mask of the occluders that cast shadows; compared with their `occluder_light_mask`." shadow_item_cull_mask: Int = 1;
    }
}

"A 2D light that shines in all directions from its position."
PointLight2D: Light2D {
    props {
        "Reach in pixels." radius: Float = 128.0, Range(1.0, 100000.0);
        "How fast it fades towards `radius`; higher falls off faster, so less of the circle is bright." falloff: Float = 1.0, Range(0.1, 10.0);
    }
}

"Even 2D light from far away, such as the sun. Shines along local +y: down when not rotated."
DirectionalLight2D: Light2D {
    props { "Occluders farther than this outside the picture cast no shadows into it, in pixels." max_distance: Float = 2000.0, Range(0.0, 1e6); }
}

"Outline that blocks 2D light with `shadow_enabled`."
LightOccluder2D: Node2D {
    props {
        "Corners as [[x, y], ...]." polygon: List = list();
        "A solid shape. Otherwise a line through the points." closed: Bool = true;
        "Bit mask of light layers; compared with the `shadow_item_cull_mask` of lights." occluder_light_mask: Int = 1;
        "How far light shines into a closed shape, in pixels, so that the lit side of a wall shows. 0 leaves the inside dark." light_depth: Float = 24.0, Range(0.0, 100000.0);
    }
}

"Darkens or tints the 2D world, so lights become visible."
CanvasModulate: Node2D {
    props { "Ambient color." color: Color = WHITE; }
}

"A curve for `PathFollow2D`."
Path2D: Node2D {
    props {
        "Points as [[x, y], ...]." points: List = list();
        "Join the end to the start." closed: Bool = false;
        "Round the path through the points." smooth: Bool = false;
    }
    methods { "Position at a distance along the path, in local space." sample "(distance: Float) -> Vec2"; "Length in pixels." get_length "() -> Float"; }
}

"Moves along its parent `Path2D`."
PathFollow2D: Node2D {
    props {
        "Distance along the path in pixels." progress: Float = 0.0;
        "Distance as 0..1." progress_ratio: Float = 0.0, Virtual;
        "Pixels per second moved automatically." speed: Float = 0.0;
        "Turn along the path." rotates: Bool = true;
        "Start again at the end." looping: Bool = true;
    }
}

"Base of 2D physics objects. Give it `CollisionShape2D` children."
CollisionObject2D: Node2D {
    props {
        "Layers this object is on." collision_layer: Int = 1, Layers;
        "Layers this object looks at." collision_mask: Int = 1, Layers;
        "Report mouse events." input_pickable: Bool = false;
    }
    signals {
        "The mouse entered the shape." mouse_entered("");
        "The mouse left the shape." mouse_exited("");
        "A mouse button was pressed on the shape." input_clicked("button: Str, position: Vec2");
    }
}

"Solid object that does not move."
StaticBody2D: CollisionObject2D {
    props {
        "Friction." friction: Float = 1.0, Range(0.0, 10.0);
        "Bounce." bounce: Float = 0.0, Range(0.0, 1.0);
        "Speed given to bodies on top, as a conveyor belt." constant_linear_velocity: Vec2 = Vec2::ZERO;
        "Solid only from above (from local -y)." one_way: Bool = false;
    }
}

"Solid object moved by script, tween or animation. Pushes and carries others."
AnimatableBody2D: StaticBody2D {}

"Moved by forces, gravity and collisions."
RigidBody2D: CollisionObject2D {
    props {
        "Mass in kilograms." mass: Float = 1.0, Range(0.001, 1e9);
        "Factor on gravity." gravity_scale: Float = 1.0;
        "Velocity in pixels per second." linear_velocity: Vec2 = Vec2::ZERO;
        "Spin in radians per second." angular_velocity: Float = 0.0;
        "Slow down of movement." linear_damp: Float = 0.0, Range(0.0, 1000.0);
        "Slow down of spin." angular_damp: Float = 0.0, Range(0.0, 1000.0);
        "Friction." friction: Float = 1.0, Range(0.0, 10.0);
        "Bounce." bounce: Float = 0.0, Range(0.0, 1.0);
        "Never rotate." lock_rotation: Bool = false;
        "Hold in place." freeze: Bool = false;
        "Prevent tunnelling at high speed." continuous_cd: Bool = false;
        "May fall asleep." can_sleep: Bool = true;
        "Emit body signals." contact_monitor: Bool = false;
        "Asleep now." sleeping: Bool = false, State;
    }
    signals {
        "Started touching a body. Needs `contact_monitor`." body_entered("body: Node");
        "Stopped touching a body. Needs `contact_monitor`." body_exited("body: Node");
    }
    methods {
        "Change velocity at once, at an offset from the center." apply_impulse "(impulse: Vec2, offset: Vec2 = [0, 0])";
        "Push during this tick." apply_force "(force: Vec2, offset: Vec2 = [0, 0])";
        "Spin at once." apply_torque_impulse "(torque: Float)";
    }
}

"Character moved by script with `move_and_slide`. Rigid bodies stop it like walls; push them with `apply_impulse` on the colliders in `slide_collisions`."
CharacterBody2D: CollisionObject2D {
    props {
        "Velocity in pixels per second, used and updated by `move_and_slide`." velocity: Vec2 = Vec2::ZERO;
        "`grounded` knows floors and walls; `floating` is for top-down games." motion_mode: Str = "grounded", Enum(&["grounded", "floating"]);
        "Up." up_direction: Vec2 = v2(0.0, -1.0);
        "Steepest walkable slope in degrees." floor_max_angle: Float = 45.0, Range(0.0, 90.0);
        "Distance that keeps the body on the floor going down." floor_snap_length: Float = 4.0, Range(0.0, 1000.0);
        "Highest step climbed automatically, in pixels." step_height: Float = 0.0, Range(0.0, 1000.0);
        "On the floor after the last move." on_floor: Bool = false, State;
        "Against a wall after the last move." on_wall: Bool = false, State;
        "Against the ceiling after the last move." on_ceiling: Bool = false, State;
        "Normal of the floor." floor_normal: Vec2 = Vec2::ZERO, State;
        "Normal of the wall." wall_normal: Vec2 = Vec2::ZERO, State;
        "Velocity of the platform below." platform_velocity: Vec2 = Vec2::ZERO, State;
        "What the last move touched: [{collider, position, normal}]." slide_collisions: List = list(), State;
    }
    methods {
        "Move by `velocity`, sliding along obstacles. Returns true if anything was touched." move_and_slide "() -> Bool";
        "Move until something is touched. Returns {collider, position, normal, remainder}, or null." move_and_collide "(motion: Vec2) -> Any";
        "Standing on the floor." is_on_floor "() -> Bool";
        "Touching a wall." is_on_wall "() -> Bool";
        "Touching the ceiling." is_on_ceiling "() -> Bool";
    }
}

"Detects bodies and areas inside it."
Area2D: CollisionObject2D {
    props {
        "Detect." monitoring: Bool = true;
        "Can be detected by other areas." monitorable: Bool = true;
        "Change of gravity inside." gravity_space_override: Str = "disabled", Enum(&["disabled", "combine", "replace"]);
        "Gravity inside in pixels per second squared." gravity: Vec2 = v2(0.0, 980.0);
    }
    signals {
        "A body came in." body_entered("body: Node");
        "A body went out." body_exited("body: Node");
        "An area came in." area_entered("area: Node");
        "An area went out." area_exited("area: Node");
    }
    methods {
        "Bodies inside." get_overlapping_bodies "() -> List";
        "Areas inside." get_overlapping_areas "() -> List";
        "Is this body or area inside?" overlaps "(node: Node) -> Bool";
    }
}

"Shape of the physics object above it."
CollisionShape2D: Node2D {
    props {
        "Shape." shape: Str = "rect", Enum(&["rect", "circle", "capsule", "segment", "polygon", "polyline"]);
        "Width and height of a rect or capsule." size: Vec2 = v2(32.0, 32.0);
        "Radius of a circle." radius: Float = 16.0, Range(0.001, 1e7);
        "Points of a segment, convex polygon or polyline." points: List = list();
        "Switch the shape off." disabled: Bool = false;
    }
}

"Looks along a line every tick."
RayCast2D: Node2D {
    props {
        "Cast." enabled: Bool = true;
        "End of the ray in local space." target_position: Vec2 = v2(0.0, 50.0);
        "Layers to hit." collision_mask: Int = 1, Layers;
        "Hit bodies." collide_with_bodies: Bool = true;
        "Hit areas." collide_with_areas: Bool = false;
        "Ignore the parent." exclude_parent: Bool = true;
        "Hit something." colliding: Bool = false, State;
        "What was hit." collider: Node = Value::Node(Default::default()), State;
        "Where, in the world." collision_point: Vec2 = Vec2::ZERO, State;
        "Surface direction." collision_normal: Vec2 = Vec2::ZERO, State;
    }
    methods { "Cast now instead of at the next tick." force_update "() -> Bool"; }
}

"Joins two 2D bodies at the position of this node. A `spring` is held at this position by `node_a` and pulls the origin of `node_b`."
Joint2D: Node2D {
    props {
        "`pin` turns freely, `spring` pulls, `groove` slides along local y, `fixed` is rigid." kind: Str = "pin", Enum(&["pin", "spring", "groove", "fixed"]);
        "First body." node_a: Path = "";
        "Second body; empty joins `node_a` to the world." node_b: Path = "";
        "Rest length of a spring or length of a groove." length: Float = 50.0;
        "Spring stiffness." stiffness: Float = 20.0;
        "Spring damping." damping: Float = 1.0;
        "Let the bodies collide with each other." collide_connected: Bool = false;
    }
}

"Finds a way around obstacles in 2D. Set `target_position`, then follow `get_next_position`."
NavigationAgent2D: Node2D {
    props {
        "Goal in the world." target_position: Vec2 = Vec2::ZERO;
        "Distance from obstacles, in pixels." radius: Float = 12.0, Range(0.0, 10000.0);
        "Cell size of the search grid." cell_size: Float = 16.0, Range(1.0, 1000.0);
        "Distance that counts as arrived." target_desired_distance: Float = 8.0;
        "Layers that block." collision_mask: Int = 1, Layers;
        "Cells searched before giving up." max_search: Int = 20000;
        "Current path." path: List = list(), State;
        "Next point of the path." path_index: Int = 0, State;
        "Goal of the current path." path_target: Vec2 = Vec2::ZERO, State;
    }
    signals { "The goal was reached." target_reached(""); }
    methods {
        "Point to move to now." get_next_position "() -> Vec2";
        "At the goal, or no way to it." is_navigation_finished "() -> Bool";
        "There is a way to the goal." is_target_reachable "() -> Bool";
    }
}

"A sound at a 2D position: panned and quieter with distance."
AudioStreamPlayer2D: Node2D {
    props {
        "Sound file." stream: Asset = "", File(SOUND);
        "Synthesised sound used when `stream` is empty." synth: Map = map(), Resource("synth");
        "Gain in decibels." volume_db: Float = 0.0, Range(-80.0, 24.0);
        "Speed and pitch factor." pitch_scale: Float = 1.0, Range(0.01, 16.0);
        "Repeat when finished." looping: Bool = false;
        "Play when the scene starts." autoplay: Bool = false;
        "Mixer bus." bus: Str = "Master";
        "Sounds that may overlap." max_polyphony: Int = 1, Range(1.0, 64.0);
        "Pixels from the centre of the view at which it becomes silent." max_distance: Float = 2000.0, Range(1.0, 1e9);
        "Hold the sound where it is." stream_paused: Bool = false;
        "Playing now. True until every overlapping sound has ended." playing: Bool = false, State;
        "Seconds into the newest sound." playback_position: Float = 0.0, State;
    }
    signals { "The sound ended by itself, and no other sound of this player is left." finished(""); }
    methods {
        "Start playing." play "(from: Float = 0)";
        "Stop, with an optional fade in seconds." stop "(fade: Float = 0)";
        "Jump to a time in seconds; plays from there if stopped." seek "(position: Float)";
    }
}

// ---------------------------------------------------------------- 3D

"Base of everything placed in 3D."
Node3D: Node {
    props {
        "Offset from the parent in metres." position: Vec3 = Vec3::ZERO;
        "Rotation as a quaternion [x, y, z, w]." quaternion: Quat = Quat::IDENTITY;
        "Rotation around x, y and z in radians, applied in YXZ order." rotation: Vec3 = Vec3::ZERO, Virtual;
        "The same in degrees." rotation_degrees: Vec3 = Vec3::ZERO, Virtual;
        "Scale." scale: Vec3 = Vec3::ONE;
        "Position in the world." global_position: Vec3 = Vec3::ZERO, Virtual;
        "Draw this node and its children." visible: Bool = true;
    }
    methods {
        "Turn so that -z points at a world position." look_at "(target: Vec3, up: Vec3 = [0, 1, 0])";
        "Turn around a local axis, in radians." rotate_object_local "(axis: Vec3, angle: Float)";
        "Turn around the y axis, in radians." rotate_y "(angle: Float)";
        "World position to local." to_local "(point: Vec3) -> Vec3";
        "Local position to world." to_global "(point: Vec3) -> Vec3";
        "World direction of local -z." get_forward "() -> Vec3";
        "World direction of local +x." get_right "() -> Vec3";
        "Show the node." show "()";
        "Hide the node." hide "()";
    }
}

"A named 3D point."
Marker3D: Node3D {}

"Base of nodes that draw in 3D."
GeometryInstance3D: Node3D {
    props {
        "Material, inline or a `.mat` file. See the `material` resource." material: Map = map(), Resource("material");
        "Cast shadows." cast_shadow: Bool = true;
        "Not drawn, and no obstacle for the sun, but it stops the light of lamps with shadows. For the whole wall of a house that is cut open for the camera." lamp_shadow_only: Bool = false;
        "Not drawn beyond this distance; 0 means always drawn." visibility_range_end: Float = 0.0;
        "For places that a `Shroud3D` shows only as a memory: `both` is drawn there too, `now` is left out because it came later, such as rubble, and `once` is drawn nowhere else, such as a house as it stood before." era: Str = "both", Enum(&["both", "now", "once"]);
        "Above 1 keeps detail for longer when a model gets small, below 1 drops it sooner. See `render.model_error` in mote.toml." lod_bias: Float = 1.0;
    }
}

"Draws a primitive, or one mesh from a glTF file."
MeshInstance3D: GeometryInstance3D {
    props {
        "Primitive, or `file` for `mesh_file`." mesh: Str = "box", Enum(&["box", "sphere", "cylinder", "capsule", "cone", "plane", "quad", "torus", "prism", "file", "custom"]);
        "Width, height and depth of the primitive." size: Vec3 = Vec3::ONE;
        "Detail of round primitives." segments: Int = 48, Range(3.0, 256.0);
        "Mesh as `models/a.glb` or `models/a.glb#MeshName`." mesh_file: Asset = "", File(MODEL);
        "Vertices of a `custom` mesh: {positions, normals, uvs, colors, indices}." custom: Map = map(), Resource("mesh");
        "Holes torn into the mesh, in its own space: `[{\"at\": [0, 1, -3], \"normal\": [0, 0, -1], \"size\": [2.5, 2], \"depth\": 0.4, \"seed\": 1}]`. See BREAKING.md." cuts: List = list();
    }
}

"Draws one mesh many times."
MultiMeshInstance3D: MeshInstance3D {
    props {
        "Placements as [[x, y, z], ...] or [[x, y, z, turn_degrees, scale], ...]. Two more numbers make one lean with the ground: how far that rises per metre along x and along z." instances: List = list();
        "Color of each instance." instance_colors: List = list();
    }
}

"Draws units of the crowd, see `crowd.add`: with a rigged `model` that walks, or with the mesh, which stands on y = 0 and looks along -z. The material's shader gets `custom`: metres walked, speed, pose and seed of the unit. In a BoneAttachment3D under another one it is held by the units of that one."
CrowdInstance3D: MeshInstance3D {
    props {
        "Set of 64 bits; units whose `look` shares one are drawn. In C# write `1L << n`." look: Int = 1;
        "Bits of `look` that are read as a number, for more kinds of bodies than there are bits: when set, only units are drawn whose `look` is the same as this node's within these bits." look_mask: Int = 0;
        "Rigged model to draw instead of the mesh." model: Asset = "", File(MODEL);
        "A simpler version of `model` with the same bones, drawn for units that are small in the picture." far_model: Asset = "", File(MODEL);
        "Height in pixels under which a unit is drawn with `far_model`." far_pixels: Float = 90.0, Range(0.0, 4096.0);
        "A finer version of `model` with the same bones, drawn for units that are large in the picture. It is loaded when the first one is." close_model: Asset = "", File(MODEL);
        "Height in pixels above which a unit is drawn with `close_model`." close_pixels: Float = 300.0, Range(0.0, 4096.0);
        "A head to look at from close by, for units that are larger still: `\"portrait\": true` in KIT.md. Same bones as `model`; the face moves, blinks and shows what `crowd.feel` says. At most six at a time." portrait_model: Asset = "", File(MODEL);
        "Height in pixels above which a unit is drawn with `portrait_model`." portrait_pixels: Float = 900.0, Range(0.0, 16384.0);
        "Moves of the model by pose: `{\"0\": {\"stand\": \"Idle\", \"walk\": \"Walk\", \"run\": \"Run\"}, \"1\": \"Aim\"}`. A list of moves is spread over the units. A move can also be `{\"move\": \"Walk\", \"speed\": 1.3, \"rate\": 1, \"loop\": true}`; `speed` is what fits the feet, in metres per second, and is found out for people. `trot` can stand between walk and run. For people who go slower than a run was recorded, `stride` 0.4 makes its steps shorter, so that it does not look like slow motion, see docs/CROWD.md. `legs` 0.94 plays it as on legs of so many metres, for a saddle that is as high for everybody. `together` true lets it go by the metres alone, for a horse in step with it, see `crowd.walked`. Without pose 0 the usual names are looked for." moves: Map = map();
        "Hands that hold something: `{\"RightHand\": {\"move\": \"Sword_Idle\", \"look\": 4}}`. Whatever the arm does, all bones below the named one stay as they are at the start of that move, for units whose `look` shares a bit. With `look_mask` only for units whose `look` is the same within those bits, as for `look_mask` of the node. Several for one bone go in a list." grips: Map = map();
        "For a thing that hangs on a bone of a crowd: where the hands of whoever has it lie on it, in the metres of its mesh. `{\"LeftHand\": {\"at\": [0.07, 0, 0], \"from\": [1, 0, 0], \"fingers\": [0, 0, 1]}}`: the hand comes from the side `from` towards the point `at`, lies on the first surface it meets, and its fingers close around it. `fingers` is where they point and can be left out. `\"ahead\": 0.06` holds a small thing with the fingers: the point is so far before the middle of the palm. `\"pinch\": [0, 1, 0]` holds it between thumb and forefinger, the way from one to the other, with `at` inside of the thing, `from` where the back of the hand looks and the other fingers curled up, or beside the forefinger along something long; with `\"flat\": true` they are closed and hardly bent, so that two hands are a cup. On a handle say `around`, the way it runs, instead of `from`: `{\"at\": [0, 0, 0.3], \"around\": [0, 0, 1]}` has the hand come from the side where the move has it, whatever the tool does, and `\"slide\": [-0.1, 0.3]` lets it slide so far along it to where the arm gets to, and `\"side\": [0, -1, 0]` has it take the handle from underneath, seen by the one who holds it. `\"poses\": [3, 4]` lets it hold only in those poses. See HANDS.md." hands: Map = map();
        "Seconds of cross-fade between moves." blend_time: Float = 0.2, Range(0.0, 2.0);
        "Names of the materials of the model that take the color of the unit, separated by commas; empty for all." tint: Str = "";
        "Degrees to turn the model by. People turn the right way by themselves, other models should look along +z." model_turn: Float = 0.0;
        "Factor for the size of the model." model_scale: Float = 1.0, Range(0.0001, 10000.0);
    }
}

"Draws one part of the landscape that `land.open` made, out to the horizon: fine near the camera, coarser far away. Its shader gets measures of the place instead of colors, see LAND.md."
LandMesh3D: GeometryInstance3D {
    props {
        "`ground`, `water`, `houses` (with bridges and rails), `near_houses` (the recipe's own meshes for those close by), `trees` (with bushes), `branches` (what is under the leaves of those that shed them: show it only while they are bare), `bare_trees` (instead of `trees` when all leaves have fallen), `plants` (grass, flowers, crops), `turf` (fine grass within 24 m, for a camera near the ground; left out on slow computers) or `rocks`." part: Str = "ground", Enum(&["ground", "water", "houses", "near_houses", "trees", "branches", "bare_trees", "plants", "turf", "rocks"]);
        "How fine things are far away; 2 looks twice as far with the same detail." detail: Float = 1.0, Range(0.2, 8.0);
    }
}

"A complete glTF model with its materials, skeleton and animations. Every human character can also play the moves of animation packs, whatever its bones are called; `packs` lists them."
Model3D: GeometryInstance3D {
    props {
        "Model file." model: Asset = "", File(MODEL);
        "Animation to play; empty shows the rest pose. One of the file, or a move of an animation pack: `Walk` or `pack/Walk`." animation: Str = "";
        "Speed factor." speed_scale: Float = 1.0;
        "Repeat the animation." looping: Bool = true;
        "Seconds of cross-fade between animations." blend_time: Float = 0.2, Range(0.0, 10.0);
        "How far the morph targets of the file are moved, by name, on top of what the animation does: `{\"jawOpen\": 0.4}`." face: Map = map();
        "Position in the animation." animation_time: Float = 0.0, State;
        "Animation being faded out." previous_animation: Str = "", State;
        "Its position." previous_time: Float = 0.0, State;
        "Progress of the cross-fade, 0..1." blend: Float = 1.0, State;
        "Animation that the state above belongs to." active_animation: Str = "", State;
    }
    signals { "A non-looping animation ended." animation_finished("name: Str"); }
    methods {
        "Play an animation from the start." play "(name: Str)";
        "Names of the animations in the file, without those of packs." get_animation_list "() -> List";
    }
}

"Follows a bone or any other named node of the `Model3D` it is a direct child of, so that its own children, such as a sword, sit in the hand. The engine sets its position, rotation and scale after every tick."
BoneAttachment3D: Node3D {
    props { "Name of the bone in the model file; `models.describe` lists them under `nodes`. For human characters also Godot's names, such as `RightHand`, and `RightGrip` or `LeftGrip` for what is held: a place in the fist that is the same on every skeleton, with y along a held stick and -z where a barrel points." bone_name: Str = ""; }
}

"An image in the 3D world. Of its `material` only color, glow and `add` count; the same holds for `Label3D` and `Particles3D`."
Sprite3D: GeometryInstance3D {
    props {
        "Image file." texture: Asset = "", File(IMG);
        "Metres per pixel." pixel_size: Float = 0.01;
        "Face the camera." billboard: Str = "enabled", Enum(&["disabled", "enabled", "y"]);
        "Tint." modulate: Color = WHITE;
        "Ignore lights." shaded: Bool = false;
        "Columns of the sprite sheet." hframes: Int = 1;
        "Rows of the sprite sheet." vframes: Int = 1;
        "Cell of the sprite sheet." frame: Int = 0;
    }
}

"Text in the 3D world."
Label3D: GeometryInstance3D {
    props {
        "Text." text: Str = "";
        "Font size in pixels." font_size: Float = 32.0;
        "Metres per pixel." pixel_size: Float = 0.005;
        "Color." modulate: Color = WHITE;
        "Outline color." outline_modulate: Color = rgba(0.0, 0.0, 0.0, 1.0);
        "Outline width in pixels." outline_size: Float = 6.0;
        "Face the camera." billboard: Str = "enabled", Enum(&["disabled", "enabled", "y"]);
        "Draw in front of everything." no_depth_test: Bool = false;
    }
}

"Emits simple 3D particles."
Particles3D: GeometryInstance3D {
    props {
        "Emit now." emitting: Bool = true;
        "Particles alive at full rate." amount: Int = 32, Range(1.0, 100000.0);
        "Seconds a particle lives." lifetime: Float = 1.0, Range(0.01, 600.0);
        "Random part of the lifetime, 0..1." lifetime_randomness: Float = 0.0, Range(0.0, 1.0);
        "Emit once, then stop." one_shot: Bool = false;
        "0 emits evenly, 1 emits everything at once." explosiveness: Float = 0.0, Range(0.0, 1.0);
        "Image; empty draws soft dots." texture: Asset = "", File(IMG);
        "Emission area." emission_shape: Str = "point", Enum(&["point", "sphere", "box", "ring"]);
        "Half size of the area." emission_extents: Vec3 = Vec3::ONE;
        "Main direction." direction: Vec3 = v3(0.0, 1.0, 0.0);
        "Spread around the direction in degrees." spread: Float = 45.0, Range(0.0, 180.0);
        "Slowest and fastest start speed." initial_velocity: Vec2 = v2(1.0, 2.0);
        "Acceleration." gravity: Vec3 = v3(0.0, -9.8, 0.0);
        "Slow down per second." damping: Float = 0.0;
        "1 lets everything fly away from the middle of the area instead of along `direction`, values between mix both." outward: Float = 0.0, Range(0.0, 1.0);
        "Slowest and fastest spin of the picture in degrees per second." angular_velocity: Vec2 = Vec2::ZERO;
        "Start with the picture turned by chance." random_turn: Bool = false;
        "Draws a particle this many seconds of its flight long, for sparks and splashes." stretch: Float = 0.0, Range(0.0, 10.0);
        "Smallest and largest size in metres." particle_size: Vec2 = v2(0.1, 0.2);
        "Size factor at the end of life." scale_end: Float = 1.0;
        "How the size gets there: 1 evenly, 0.3 nearly at once and then slowly, as smoke does." scale_curve: Float = 1.0, Range(0.05, 10.0);
        "Colors over life, evenly spaced." colors: List = vec![Value::from("#ffffff"), Value::from("#ffffff00")];
        "Add light instead of covering." additive: Bool = false;
        "Take light and shadow from the scene, as a cloud does. For smoke and dust." shaded: Bool = false;
        "Metres over which it fades where it meets something solid, instead of ending in a line. 0 is off." softness: Float = 0.0, Range(0.0, 100.0);
        "Columns of a sheet of pictures." hframes: Int = 1, Range(1.0, 64.0);
        "Rows of a sheet of pictures." vframes: Int = 1, Range(1.0, 64.0);
        "Go through the sheet during the life of a particle. Without it each one keeps a picture chosen by chance." animated: Bool = false;
        "Bounce off a floor at the height of the node. `damping` has no effect then." collide_floor: Bool = false;
        "Way up out of that floor, for slopes." floor_normal: Vec3 = v3(0.0, 1.0, 0.0);
        "Speed that a bounce leaves." bounce: Float = 0.3, Range(0.0, 1.0);
        "Boxes that are looked into, such as open houses, as their middle, half size, middle, half size and so on in the world. No particle is drawn in front of or inside them, so rain never seems to fall in a room." clear_view: List = list();
        "Same number, same particles. 0 takes one from the node." seed: Int = 0;
        "Counts up at each restart." restart_count: Int = 0, State;
        "Game time of the last restart in seconds." start_time: Float = 0.0, State;
    }
    signals { "A one shot emission ended." finished(""); }
    methods { "Emit from the start." restart "()"; }
}

"Throws pieces that fly, tumble, bounce on a floor at the height of the node, and stay where they come to rest: bricks, planks, splinters, shell cases. Draws the mesh of the node for each. Where every piece is follows from the properties and the time alone, so thousands cost no game time, and saving, rewind and replay need nothing. Pieces touch nothing but the floor."
Debris3D: MeshInstance3D {
    props {
        "Number of pieces." amount: Int = 24, Range(1.0, 5000.0);
        "Same number, same flight. 0 takes one from the node." seed: Int = 0;
        "Where they start: anywhere within this half size." emission_extents: Vec3 = v3(0.3, 0.3, 0.3);
        "Main direction." direction: Vec3 = v3(0.0, 1.0, 0.0);
        "Spread around the direction in degrees." spread: Float = 45.0, Range(0.0, 180.0);
        "1 lets everything fly away from the middle of the area instead of along `direction`, values between mix both." outward: Float = 0.0, Range(0.0, 1.0);
        "Slowest and fastest start speed." initial_velocity: Vec2 = v2(3.0, 9.0);
        "Seconds within which they set off." delay: Float = 0.0, Range(0.0, 60.0);
        "Downward acceleration." gravity: Float = 9.8, Range(0.1, 1000.0);
        "Slowest and fastest tumbling in degrees per second." angular_velocity: Vec2 = v2(90.0, 720.0);
        "Smallest and largest factor on the size of the mesh." piece_scale: Vec2 = v2(0.5, 1.2);
        "How much width, height and depth of a piece differ from the mesh, by chance." unevenness: Float = 0.3, Range(0.0, 0.9);
        "Speed that a bounce leaves." bounce: Float = 0.3, Range(0.0, 0.9);
        "Way up out of the floor, for slopes." floor_normal: Vec3 = v3(0.0, 1.0, 0.0);
        "How far above the node they start." start_height: Float = 0.0;
        "Colors that the pieces take by chance." colors: List = list();
        "Seconds until they have shrunk away; 0 lets them lie there for good." lifetime: Float = 0.0, Range(0.0, 1e6);
        "Counts up at each restart." restart_count: Int = 0, State;
        "Game time of the last restart in seconds." start_time: Float = 0.0, State;
    }
    methods { "Throw them again." restart "()"; }
}

"Decides what is visible in 3D. Looks along -z."
Camera3D: Node3D {
    props {
        "Use this camera. The last current one in the tree wins." current: Bool = true;
        "Projection." projection: Str = "perspective", Enum(&["perspective", "orthogonal"]);
        "Vertical field of view in degrees." fov: Float = 75.0, Range(1.0, 179.0);
        "Height of the view in metres for `orthogonal`." size: Float = 10.0, Range(0.001, 1e6);
        "Nearest visible distance." near: Float = 0.05, Range(0.001, 1000.0);
        "Farthest visible distance." far: Float = 1000.0, Range(0.1, 1e7);
        "Places that should stay in sight as [[x, y, z, radius], ...], the first 16. A fifth number from 0 to 1 says how far it is open, to fade one in. Shaders open up in front of them with `revealed`." reveal: List = list();
        "How much of what opens for `reveal` also lets the light of the sun through, so that such a place in a wood is not dark. 0 keeps the whole shadow." reveal_light: Float = 0.0, Range(0.0, 1.0);
        "Glass and film, inline or a file: depth of field, film stocks, grain. Empty is a perfect eye. See the `lens` resource." lens: Map = map(), Resource("lens");
        "Remaining shake strength." shake_strength: Float = 0.0, State;
        "How fast the shake fades, per second." shake_decay: Float = 5.0;
        "Current shake offset." shake_offset: Vec3 = Vec3::ZERO, State;
    }
    methods {
        "Shake the view." shake "(strength: Float, decay: Float = 5)";
        "World position to window pixels; z is the distance, negative when behind." unproject_position "(point: Vec3) -> Vec3";
        "Start of the ray through a window position." project_ray_origin "(screen: Vec2) -> Vec3";
        "Direction of the ray through a window position." project_ray_normal "(screen: Vec2) -> Vec3";
    }
}

"Pulls its children towards it when something is in the way. For third person cameras."
SpringArm3D: Node3D {
    props {
        "Wanted length along +z." spring_length: Float = 3.0;
        "Radius of the test sphere." margin: Float = 0.2;
        "Layers that block." collision_mask: Int = 1, Layers;
        "Current length." hit_length: Float = 3.0, State;
    }
}

"Base of 3D lights."
Light3D: Node3D {
    props {
        "Color." light_color: Color = WHITE;
        "Strength." light_energy: Float = 1.0, Range(0.0, 1000.0);
        "Radius in metres, for lamps: nearer than that nothing gets brighter. A lantern among people wants 1 or so, or faces beside it burn out." light_size: Float = 0.1, Range(0.01, 100.0);
        "Cast shadows." shadow_enabled: Bool = false;
        "For lamps with `shadow_enabled`: only what stands still casts shadows, and they are drawn once and kept until something within reach changes. So many lamps can stop at walls for little. People, and what is moving, cast none." shadow_kept: Bool = false;
    }
}
"Sun light, shining along -z."
DirectionalLight3D: Light3D {
    props { "Distance covered by shadows." shadow_max_distance: Float = 80.0; }
}
"Light in all directions."
OmniLight3D: Light3D {
    props { "Reach in metres." omni_range: Float = 5.0, Range(0.01, 10000.0); }
}
"Cone of light along -z."
SpotLight3D: Light3D {
    props {
        "Reach in metres." spot_range: Float = 10.0, Range(0.01, 10000.0);
        "Half angle in degrees." spot_angle: Float = 45.0, Range(0.1, 89.0);
        "Softness of the edge, 0..1." spot_softness: Float = 0.2, Range(0.0, 1.0);
    }
}

"Sky, ambient light, fog and screen effects. In a 2D scene bloom, vignette, contrast and saturation work on layers up to 0."
WorldEnvironment: Node {
    props {
        "Settings, inline or a `.env` file. See the `environment` resource." environment: Map = map(), Resource("environment");
    }
}

"Fog of war: hides the land around itself that a side does not know, and dims what it does not see now. Scripts say who looks around with `shroud.look`, see SHROUD.md. The first one in the scene counts."
Shroud3D: Node3D {
    props {
        "Whose view is shown." side: Int = 0;
        "How much of it there is; 0 shows everything." strength: Float = 1.0, Range(0.0, 1.0);
        "Color of the drifting clouds over what nobody knows." unknown_color: Color = rgba(0.16, 0.17, 0.195, 1.0);
        "Light that is left on what was seen before and is not in sight." seen_light: Float = 0.5, Range(0.0, 2.0);
        "Color that is left there." seen_saturation: Float = 0.45, Range(0.0, 1.0);
        "Tint of what is only remembered. It has a light of its own, whatever the hour." memory_color: Color = rgba(1.0, 0.9, 0.74, 1.0);
        "How bright that light is." memory_light: Float = 0.8, Range(0.0, 100.0);
        "Color that things keep in it." memory_saturation: Float = 0.5, Range(0.0, 1.0);
        "The borders between all of these fade over about twice so many metres." fray: Float = 5.0, Range(0.0, 50.0);
        "Slow veils and small twinkling lights in the unknown, as for a night sky; 0 has none." lights: Float = 0.0, Range(0.0, 1.0);
    }
}

"Base of 3D physics objects. Give it `CollisionShape3D` children."
CollisionObject3D: Node3D {
    props {
        "Layers this object is on." collision_layer: Int = 1, Layers;
        "Layers this object looks at." collision_mask: Int = 1, Layers;
        "Report mouse events." input_pickable: Bool = false;
    }
    signals {
        "The mouse entered the shape." mouse_entered("");
        "The mouse left the shape." mouse_exited("");
        "A mouse button was pressed on the shape." input_clicked("button: Str, position: Vec3");
    }
}
"Solid object that does not move."
StaticBody3D: CollisionObject3D {
    props {
        "Friction." friction: Float = 1.0, Range(0.0, 10.0);
        "Bounce." bounce: Float = 0.0, Range(0.0, 1.0);
        "Speed given to bodies on top." constant_linear_velocity: Vec3 = Vec3::ZERO;
    }
}
"Solid object moved by script, tween or animation. Pushes and carries others."
AnimatableBody3D: StaticBody3D {}
"Moved by forces, gravity and collisions."
RigidBody3D: CollisionObject3D {
    props {
        "Mass in kilograms." mass: Float = 1.0, Range(0.001, 1e9);
        "Factor on gravity." gravity_scale: Float = 1.0;
        "Velocity in metres per second." linear_velocity: Vec3 = Vec3::ZERO;
        "Spin in radians per second." angular_velocity: Vec3 = Vec3::ZERO;
        "Slow down of movement." linear_damp: Float = 0.0, Range(0.0, 1000.0);
        "Slow down of spin." angular_damp: Float = 0.0, Range(0.0, 1000.0);
        "Friction." friction: Float = 1.0, Range(0.0, 10.0);
        "Bounce." bounce: Float = 0.0, Range(0.0, 1.0);
        "Never rotate." lock_rotation: Bool = false;
        "Hold in place." freeze: Bool = false;
        "Prevent tunnelling at high speed." continuous_cd: Bool = false;
        "May fall asleep." can_sleep: Bool = true;
        "Emit body signals." contact_monitor: Bool = false;
        "Asleep now." sleeping: Bool = false, State;
    }
    signals {
        "Started touching a body. Needs `contact_monitor`." body_entered("body: Node");
        "Stopped touching a body. Needs `contact_monitor`." body_exited("body: Node");
    }
    methods {
        "Change velocity at once, at an offset from the center." apply_impulse "(impulse: Vec3, offset: Vec3 = [0, 0, 0])";
        "Push during this tick." apply_force "(force: Vec3, offset: Vec3 = [0, 0, 0])";
        "Spin at once." apply_torque_impulse "(torque: Vec3)";
    }
}
"Character moved by script with `move_and_slide`. Rigid bodies stop it like walls; push them with `apply_impulse` on the colliders in `slide_collisions`."
CharacterBody3D: CollisionObject3D {
    props {
        "Velocity in metres per second, used and updated by `move_and_slide`." velocity: Vec3 = Vec3::ZERO;
        "`grounded` knows floors and walls; `floating` is for flying and swimming." motion_mode: Str = "grounded", Enum(&["grounded", "floating"]);
        "Up." up_direction: Vec3 = v3(0.0, 1.0, 0.0);
        "Steepest walkable slope in degrees." floor_max_angle: Float = 45.0, Range(0.0, 90.0);
        "Distance that keeps the body on the floor going down." floor_snap_length: Float = 0.1, Range(0.0, 100.0);
        "Highest step climbed automatically, in metres." step_height: Float = 0.0, Range(0.0, 10.0);
        "On the floor after the last move." on_floor: Bool = false, State;
        "Against a wall after the last move." on_wall: Bool = false, State;
        "Against the ceiling after the last move." on_ceiling: Bool = false, State;
        "Normal of the floor." floor_normal: Vec3 = Vec3::ZERO, State;
        "Normal of the wall." wall_normal: Vec3 = Vec3::ZERO, State;
        "Velocity of the platform below." platform_velocity: Vec3 = Vec3::ZERO, State;
        "What the last move touched: [{collider, position, normal}]." slide_collisions: List = list(), State;
    }
    methods {
        "Move by `velocity`, sliding along obstacles. Returns true if anything was touched." move_and_slide "() -> Bool";
        "Move until something is touched. Returns {collider, position, normal, remainder}, or null." move_and_collide "(motion: Vec3) -> Any";
        "Standing on the floor." is_on_floor "() -> Bool";
        "Touching a wall." is_on_wall "() -> Bool";
        "Touching the ceiling." is_on_ceiling "() -> Bool";
    }
}
"Detects bodies and areas inside it."
Area3D: CollisionObject3D {
    props {
        "Detect." monitoring: Bool = true;
        "Can be detected by other areas." monitorable: Bool = true;
        "Change of gravity inside." gravity_space_override: Str = "disabled", Enum(&["disabled", "combine", "replace"]);
        "Gravity inside in metres per second squared." gravity: Vec3 = v3(0.0, -9.8, 0.0);
    }
    signals {
        "A body came in." body_entered("body: Node");
        "A body went out." body_exited("body: Node");
        "An area came in." area_entered("area: Node");
        "An area went out." area_exited("area: Node");
    }
    methods {
        "Bodies inside." get_overlapping_bodies "() -> List";
        "Areas inside." get_overlapping_areas "() -> List";
        "Is this body or area inside?" overlaps "(node: Node) -> Bool";
    }
}
"Shape of the physics object above it."
CollisionShape3D: Node3D {
    props {
        "Shape. `mesh` is the exact triangles and only suits static bodies; `convex` is its hull." shape: Str = "box", Enum(&["box", "sphere", "capsule", "cylinder", "cone", "plane", "convex", "mesh", "heightfield"]);
        "Width, height and depth." size: Vec3 = Vec3::ONE;
        "Radius of a sphere, capsule, cylinder or cone." radius: Float = 0.5, Range(0.0001, 1e6);
        "Total height of a capsule, cylinder or cone." height: Float = 2.0, Range(0.0001, 1e6);
        "Model for `convex` and `mesh`; empty uses a sibling MeshInstance3D or Model3D." mesh_file: Asset = "", File(MODEL);
        "Rows of heights for `heightfield`, spread over `size`: columns along x, rows along z, heights times `size.y`." heights: List = list();
        "Switch the shape off." disabled: Bool = false;
    }
}
"Looks along a line every tick."
RayCast3D: Node3D {
    props {
        "Cast." enabled: Bool = true;
        "End of the ray in local space." target_position: Vec3 = v3(0.0, -1.0, 0.0);
        "Layers to hit." collision_mask: Int = 1, Layers;
        "Hit bodies." collide_with_bodies: Bool = true;
        "Hit areas." collide_with_areas: Bool = false;
        "Ignore the parent." exclude_parent: Bool = true;
        "Hit something." colliding: Bool = false, State;
        "What was hit." collider: Node = Value::Node(Default::default()), State;
        "Where, in the world." collision_point: Vec3 = Vec3::ZERO, State;
        "Surface direction." collision_normal: Vec3 = Vec3::ZERO, State;
    }
    methods { "Cast now instead of at the next tick." force_update "() -> Bool"; }
}
"Joins two 3D bodies at the position of this node. A `spring` is held at this position by `node_a` and pulls the origin of `node_b`."
Joint3D: Node3D {
    props {
        "`pin` is a ball joint, `hinge` turns around local z, `slider` moves along local x, `spring` pulls, `fixed` is rigid." kind: Str = "pin", Enum(&["pin", "hinge", "slider", "spring", "fixed"]);
        "First body." node_a: Path = "";
        "Second body; empty joins `node_a` to the world." node_b: Path = "";
        "Lowest and highest angle in degrees or distance in metres; equal means free." limits: Vec2 = Vec2::ZERO;
        "Motor speed in radians or metres per second." motor_speed: Float = 0.0;
        "Strongest motor force; 0 switches the motor off." motor_force: Float = 0.0;
        "Rest length of a spring." length: Float = 1.0;
        "Spring stiffness." stiffness: Float = 50.0;
        "Spring damping." damping: Float = 2.0;
        "Let the bodies collide with each other." collide_connected: Bool = false;
    }
}
"Finds a way around obstacles on the ground (x and z)."
NavigationAgent3D: Node3D {
    props {
        "Goal in the world." target_position: Vec3 = Vec3::ZERO;
        "Distance from obstacles." radius: Float = 0.5, Range(0.0, 1000.0);
        "Height that must be free." height: Float = 1.8;
        "Highest climbable step." max_climb: Float = 0.4;
        "Cell size of the search grid." cell_size: Float = 0.5, Range(0.01, 100.0);
        "Distance that counts as arrived." target_desired_distance: Float = 0.6;
        "Layers that block." collision_mask: Int = 1, Layers;
        "Cells searched before giving up." max_search: Int = 20000;
        "Current path." path: List = list(), State;
        "Next point of the path." path_index: Int = 0, State;
        "Goal of the current path." path_target: Vec3 = Vec3::ZERO, State;
    }
    signals { "The goal was reached." target_reached(""); }
    methods {
        "Point to move to now." get_next_position "() -> Vec3";
        "At the goal, or no way to it." is_navigation_finished "() -> Bool";
        "There is a way to the goal." is_target_reachable "() -> Bool";
    }
}
"A sound at a 3D position."
AudioStreamPlayer3D: Node3D {
    props {
        "Sound file." stream: Asset = "", File(SOUND);
        "Synthesised sound used when `stream` is empty." synth: Map = map(), Resource("synth");
        "Gain in decibels." volume_db: Float = 0.0, Range(-80.0, 24.0);
        "Speed and pitch factor." pitch_scale: Float = 1.0, Range(0.01, 16.0);
        "Repeat when finished." looping: Bool = false;
        "Play when the scene starts." autoplay: Bool = false;
        "Mixer bus." bus: Str = "Master";
        "Sounds that may overlap." max_polyphony: Int = 1, Range(1.0, 64.0);
        "Full volume up to this distance." unit_size: Float = 5.0, Range(0.01, 1e6);
        "Silent beyond this distance." max_distance: Float = 60.0, Range(0.01, 1e9);
        "Pitch change from relative movement; 1 is physical, 0 is off." doppler: Float = 0.0, Range(0.0, 10.0);
        "Hold the sound where it is." stream_paused: Bool = false;
        "Playing now. True until every overlapping sound has ended." playing: Bool = false, State;
        "Seconds into the newest sound." playback_position: Float = 0.0, State;
    }
    signals { "The sound ended by itself, and no other sound of this player is left." finished(""); }
    methods {
        "Start playing." play "(from: Float = 0)";
        "Stop, with an optional fade in seconds." stop "(fade: Float = 0)";
        "Jump to a time in seconds; plays from there if stopped." seek "(position: Float)";
    }
}

// ---------------------------------------------------------------- UI

"A user interface written in HTML and styled with CSS, drawn over the game."
UILayer: Node {
    props {
        "Markup file. See docs/UI_CSS.md for the supported HTML and CSS." document: Asset = "", File(&["html"]);
        "Style files, applied in order after the document's own." stylesheets: List = list();
        "Values shown by `{{name}}`, `data-if` and `data-for` in the markup." data: Map = map();
        "Draw order; higher is in front." layer: Int = 10;
        "Show the interface." visible: Bool = true;
        "Element id that gets focus when shown, so a gamepad can navigate." focus: Str = "";
        "Classes, attributes, styles, values, scroll and offsets changed at run time, by element id. `overrides.list.scroll` is a Vector2 in pixels, for the element with the id `list`." overrides: Map = map(), State;
        "Id of the focused element." focused: Str = "", State;
        "Id of the element under the mouse." hovered: Str = "", State;
        "The player wants little motion: `@media (prefers-reduced-motion: reduce)` applies." reduced_motion: Bool = false;
    }
    signals {
        "An element with an id was clicked, tapped or activated by gamepad." clicked("id: Str");
        "The value of an input, slider, checkbox or select changed." changed("id: Str, value: Any");
        "Enter was pressed in a text input." submitted("id: Str, value: Str");
        "Focus moved." focus_changed("id: Str");
        "A mouse button or finger went down on an element with an id. `event` has position, local, size, button and pointer." pressed("id: Str, event: Map");
        "It went up again, wherever it was by then." released("id: Str, event: Map");
        "The mouse wheel turned over an element with an id and nothing there scrolled; `event.delta` is in pixels." wheel("id: Str, event: Map");
        "An element with `data-drag` was picked up." drag_started("id: Str, event: Map");
        "The pointer moved while dragging. `event` also has start, offset, delta and target." dragged("id: Str, event: Map");
        "A drag ended over the `data-drop` element `target`, or over none. `event.cancelled` tells that the player gave up." dropped("id: Str, target: Str, event: Map");
    }
    methods {
        "Set one value of `data`; dots reach into maps." set_data "(key: Str, value: Any)";
        "Replace the text of an element. `target` is a CSS selector." set_text "(target: Str, text: Str)";
        "Add or remove a class." set_class "(target: Str, name: Str, on: Bool = true)";
        "Set one CSS property on elements." set_style "(target: Str, property: Str, value: Str)";
        "Set an attribute." set_attribute "(target: Str, name: Str, value: Str)";
        "Put text on the clipboard of the computer, as Ctrl C does." copy "(text: Str)";
        "Current value of an input, slider, checkbox or select." get_value "(target: Str) -> Any";
        "Set the value of an input, slider, checkbox or select." set_value "(target: Str, value: Any)";
        "Move focus to an element." grab_focus "(target: Str)";
        "Click an element as the player would." click "(target: Str) -> Bool";
        "Place of an element on the screen as [x, y, width, height]." get_rect "(target: Str) -> Vec4";
        "Id of the topmost element at a point, or an empty string." element_at "(point: Vec2) -> Str";
        "How far the content of an element is scrolled." get_scroll "(target: Str) -> Vec2";
        "Scroll the content of an element." set_scroll "(target: Str, offset: Vec2)";
        "Scroll everything around an element so that it can be seen." scroll_into_view "(target: Str)";
        "How far an element was moved from its place, by `set_offset` or by dragging." get_offset "(target: Str) -> Vec2";
        "Move an element from its place without changing the layout." set_offset "(target: Str, offset: Vec2)";
        "Show the interface." show "()";
        "Hide the interface." hide "()";
    }
}
}
